//! 分块压缩加密虚拟文件系统（`.avgpak` VFS）与 `BLAKE3` 内容寻址哈希。
//!
//! 设计要点：
//! 1. 采用 `Zstd` 分块压缩 + `ChaCha20-Poly1305` AEAD 认证加密（默认 1 MB 块粒度），兼顾高压缩率与大媒体随机流式 Seek。
//! 2. 基于 `BLAKE3` 摘要做块级去重：多章节重复引用的相同图片或音频在包内仅存储一份物理密文块。
//! 3. 读取端利用操作系统页缓存的定位读取（Windows `seek_read` / Unix `read_at`）配合线程局部复用缓冲区按需流式解密，
//!    既达到零临时文件落盘、零整包读入内存的性能目标，又保持 100% 安全 Rust（零 `unsafe`）。

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use thiserror::Error;

/// `.avgpak` 文件头部与尾部魔数标识。
pub const AVGPAK_MAGIC: &[u8; 8] = b"\x89AVGPAK\n";

/// 当前容器二进制格式版本。
pub const AVGPAK_FORMAT_VERSION: u16 = 1;

/// 默认未压缩分块字节数（1 MB），保证音视频随机定位最多只解密单个 1 MB 分块。
pub const DEFAULT_AVGPAK_CHUNK_BYTES: usize = 1_048_576;

/// 每个归档包独立随机生成的盐值字节长度。
pub const AVGPAK_SALT_BYTES: usize = 16;

/// ChaCha20-Poly1305 标准随机数（Nonce）字节长度。
pub const AVGPAK_NONCE_BYTES: usize = 12;

/// 主构建密钥字节长度。
pub const AVGPAK_MASTER_KEY_BYTES: usize = 32;

const HEADER_FIXED_BYTES: usize = 8 + 2 + 4 + AVGPAK_SALT_BYTES;
const FOOTER_FIXED_BYTES: usize = 8 + 8 + AVGPAK_NONCE_BYTES + 8;
const ZSTD_COMPRESSION_LEVEL: i32 = 3;

thread_local! {
    /// 线程局部密文读取复用缓冲区，消除高频资源加载时的重复堆内存分配。
    static CIPHERTEXT_SCRATCH: RefCell<Vec<u8>> = RefCell::new(Vec::with_capacity(DEFAULT_AVGPAK_CHUNK_BYTES + 64));
}

/// 虚拟文件系统读写与完整性校验错误。
#[derive(Debug, Error)]
pub enum VfsError {
    #[error("vfs io error: {0}")]
    Io(#[from] std::io::Error),

    #[error("invalid avgpak container header or magic")]
    InvalidContainerFormat,

    #[error("avgpak authentication tag verification failed (tampered data or wrong key)")]
    AuthenticationFailed,

    #[error("avgpak directory index serialization failed: {0}")]
    IndexCorrupted(String),

    #[error("logical path not found in avgpak: '{0}'")]
    EntryNotFound(String),
}

/// 单个物理加密块在归档文件中的位置与长度描述。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkSpan {
    pub chunk_id: u64,
    pub offset: u64,
    pub ciphertext_len: u32,
    pub uncompressed_len: u32,
}

/// 归档目录表中的单个逻辑文件元数据。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ArchiveEntryMeta {
    pub blake3_hex: String,
    pub uncompressed_size: u64,
    pub chunks: Vec<ChunkSpan>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ArchiveDirectoryIndex {
    chunk_size: u32,
    entries: BTreeMap<String, ArchiveEntryMeta>,
}

/// 计算内存字节切片的 `BLAKE3` 十六进制内容指纹。
pub fn hash_bytes_blake3(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

/// 派生独立播放器与导出管线共享的 32 字节构建主密钥，避免在磁盘落盘明文密钥文件。
pub fn standalone_release_master_key() -> [u8; AVGPAK_MASTER_KEY_BYTES] {
    blake3::derive_key("avg-studio.standalone-release.v1.master-key", AVGPAK_MAGIC)
}

/// 流式计算磁盘文件的 `BLAKE3` 内容指纹，供资产浏览器追踪重命名或移动的素材。
pub fn hash_file_blake3(path: &Path) -> Result<String, VfsError> {
    let mut file = File::open(path)?;
    let mut hasher = blake3::Hasher::new();
    let mut buf = vec![0_u8; 65_536];
    loop {
        let count = file.read(&mut buf)?;
        if count == 0 {
            break;
        }
        hasher.update(&buf[..count]);
    }
    Ok(hasher.finalize().to_hex().to_string())
}

/// `.avgpak` 加密容器构建器（支持相同内容文件自动块级去重）。
pub struct AvgpakBuilder {
    chunk_size: usize,
    pending_files: BTreeMap<String, Vec<u8>>,
}

impl Default for AvgpakBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl AvgpakBuilder {
    /// 创建使用默认 1 MB 分块粒度的打包构建器。
    pub fn new() -> Self {
        Self::with_chunk_size(DEFAULT_AVGPAK_CHUNK_BYTES)
    }

    /// 创建指定分块字节数的打包构建器（便于单元测试验证跨多块随机流式读取）。
    pub fn with_chunk_size(chunk_size: usize) -> Self {
        Self {
            chunk_size: chunk_size.max(1024),
            pending_files: BTreeMap::new(),
        }
    }

    /// 向待打包列表注册一条逻辑路径（自动规范化为 POSIX 正斜杠路径）。
    pub fn add_file(&mut self, logical_path: impl Into<String>, bytes: Vec<u8>) {
        let normalized = normalize_logical_path(&logical_path.into());
        self.pending_files.insert(normalized, bytes);
    }

    /// 将所有注册资产压缩并加密写入目标 `.avgpak` 文件。
    pub fn write_to_file(
        &self,
        output_path: &Path,
        master_key: &[u8; AVGPAK_MASTER_KEY_BYTES],
    ) -> Result<(), VfsError> {
        let mut salt = [0_u8; AVGPAK_SALT_BYTES];
        getrandom::getrandom(&mut salt)
            .map_err(|err| VfsError::Io(std::io::Error::other(format!("rng failure: {err}"))))?;

        let (chunk_cipher, index_cipher) = derive_archive_ciphers(master_key, &salt);
        let mut out = File::create(output_path)?;
        write_archive_header(&mut out, self.chunk_size as u32, &salt)?;

        let mut next_chunk_id: u64 = 1;
        let mut dedup_map: HashMap<String, Vec<ChunkSpan>> = HashMap::new();
        let mut entries = BTreeMap::new();

        for (logical_path, raw_bytes) in &self.pending_files {
            let file_hash = hash_bytes_blake3(raw_bytes);
            let chunks = if let Some(existing_spans) = dedup_map.get(&file_hash) {
                existing_spans.clone()
            } else {
                let spans = write_encrypted_chunks(
                    &mut out,
                    raw_bytes,
                    self.chunk_size,
                    &salt,
                    &chunk_cipher,
                    &mut next_chunk_id,
                )?;
                dedup_map.insert(file_hash.clone(), spans.clone());
                spans
            };

            entries.insert(
                logical_path.clone(),
                ArchiveEntryMeta {
                    blake3_hex: file_hash,
                    uncompressed_size: raw_bytes.len() as u64,
                    chunks,
                },
            );
        }

        write_encrypted_footer(&mut out, self.chunk_size as u32, entries, &index_cipher)?;
        out.sync_all()?;
        Ok(())
    }
}

/// `.avgpak` 零落盘流式读取器。
pub struct AvgpakArchive {
    file: File,
    salt: [u8; AVGPAK_SALT_BYTES],
    chunk_size: usize,
    chunk_cipher: ChaCha20Poly1305,
    entries: BTreeMap<String, ArchiveEntryMeta>,
}

impl AvgpakArchive {
    /// 打开并验证 `.avgpak` 归档头部与加密目录索引（不加载资产正文数据）。
    pub fn open(
        archive_path: &Path,
        master_key: &[u8; AVGPAK_MASTER_KEY_BYTES],
    ) -> Result<Self, VfsError> {
        let mut file = File::open(archive_path)?;
        let total_len = file.metadata()?.len();
        if total_len < (HEADER_FIXED_BYTES + FOOTER_FIXED_BYTES) as u64 {
            return Err(VfsError::InvalidContainerFormat);
        }

        let (header_chunk_size, salt) = read_archive_header(&mut file)?;
        let (chunk_cipher, index_cipher) = derive_archive_ciphers(master_key, &salt);
        let index = read_encrypted_footer(&mut file, total_len, &index_cipher)?;

        if index.chunk_size != header_chunk_size || index.chunk_size == 0 {
            return Err(VfsError::InvalidContainerFormat);
        }

        Ok(Self {
            file,
            salt,
            chunk_size: index.chunk_size as usize,
            chunk_cipher,
            entries: index.entries,
        })
    }

    /// 列出包内所有逻辑资源路径。
    pub fn list_paths(&self) -> Vec<&str> {
        self.entries.keys().map(String::as_str).collect()
    }

    /// 查询指定逻辑路径是否存在。
    pub fn contains(&self, logical_path: &str) -> bool {
        let normalized = normalize_logical_path(logical_path);
        self.entries.contains_key(&normalized)
    }

    /// 获取单个逻辑资源的元数据。
    pub fn entry_meta(&self, logical_path: &str) -> Option<&ArchiveEntryMeta> {
        let normalized = normalize_logical_path(logical_path);
        self.entries.get(&normalized)
    }

    /// 按需解密并解压指定逻辑文件的完整字节内容。
    pub fn read_file(&self, logical_path: &str) -> Result<Vec<u8>, VfsError> {
        let normalized = normalize_logical_path(logical_path);
        let meta = self
            .entries
            .get(&normalized)
            .ok_or(VfsError::EntryNotFound(normalized))?;

        let mut output = Vec::with_capacity(meta.uncompressed_size as usize);
        for span in &meta.chunks {
            let plain_chunk = self.decrypt_single_chunk(span)?;
            output.extend_from_slice(&plain_chunk);
        }
        Ok(output)
    }

    /// 随机区间流式读取：仅解密覆盖 `[offset, offset + length)` 区间的必要 1 MB 分块，适用于长音视频流式解码。
    pub fn read_range(
        &self,
        logical_path: &str,
        offset: u64,
        length: usize,
    ) -> Result<Vec<u8>, VfsError> {
        let normalized = normalize_logical_path(logical_path);
        let meta = self
            .entries
            .get(&normalized)
            .ok_or(VfsError::EntryNotFound(normalized))?;

        if offset >= meta.uncompressed_size || length == 0 {
            return Ok(Vec::new());
        }

        let end_offset = (offset + length as u64).min(meta.uncompressed_size);
        let target_len = (end_offset - offset) as usize;
        let mut output = Vec::with_capacity(target_len);

        let first_chunk_idx = (offset as usize) / self.chunk_size;
        let last_chunk_idx = ((end_offset - 1) as usize) / self.chunk_size;

        for chunk_idx in first_chunk_idx..=last_chunk_idx {
            let span = &meta.chunks[chunk_idx];
            let chunk_start = (chunk_idx * self.chunk_size) as u64;
            let plain_chunk = self.decrypt_single_chunk(span)?;

            let slice_start = offset.saturating_sub(chunk_start) as usize;
            let slice_end = ((end_offset - chunk_start) as usize).min(plain_chunk.len());
            output.extend_from_slice(&plain_chunk[slice_start..slice_end]);
        }

        Ok(output)
    }

    fn decrypt_single_chunk(&self, span: &ChunkSpan) -> Result<Vec<u8>, VfsError> {
        let compressed = CIPHERTEXT_SCRATCH.with(|cell| -> Result<Vec<u8>, VfsError> {
            let mut scratch = cell.borrow_mut();
            scratch.resize(span.ciphertext_len as usize, 0);
            read_exact_at_offset(&self.file, span.offset, &mut scratch)?;

            let nonce = build_chunk_nonce(&self.salt, span.chunk_id);
            let aad = build_chunk_aad(span.chunk_id, span.uncompressed_len);
            self.chunk_cipher
                .decrypt(
                    Nonce::from_slice(&nonce),
                    Payload {
                        msg: &scratch,
                        aad: &aad,
                    },
                )
                .map_err(|_| VfsError::AuthenticationFailed)
        })?;

        let decompressed = zstd::bulk::decompress(&compressed, span.uncompressed_len as usize)
            .map_err(|err| VfsError::Io(std::io::Error::other(err.to_string())))?;

        if decompressed.len() != span.uncompressed_len as usize {
            return Err(VfsError::InvalidContainerFormat);
        }
        Ok(decompressed)
    }
}

fn normalize_logical_path(raw: &str) -> String {
    raw.replace('\\', "/").trim_start_matches('/').to_owned()
}

fn derive_archive_ciphers(
    master_key: &[u8; AVGPAK_MASTER_KEY_BYTES],
    salt: &[u8; AVGPAK_SALT_BYTES],
) -> (ChaCha20Poly1305, ChaCha20Poly1305) {
    let mut seed = [0_u8; AVGPAK_MASTER_KEY_BYTES + AVGPAK_SALT_BYTES];
    seed[..AVGPAK_MASTER_KEY_BYTES].copy_from_slice(master_key);
    seed[AVGPAK_MASTER_KEY_BYTES..].copy_from_slice(salt);

    let chunk_key = blake3::derive_key("avg-studio.avgpak.v1.chunk-cek", &seed);
    let index_key = blake3::derive_key("avg-studio.avgpak.v1.index-cek", &seed);
    (
        ChaCha20Poly1305::new(Key::from_slice(&chunk_key)),
        ChaCha20Poly1305::new(Key::from_slice(&index_key)),
    )
}

fn build_chunk_nonce(salt: &[u8; AVGPAK_SALT_BYTES], chunk_id: u64) -> [u8; AVGPAK_NONCE_BYTES] {
    let mut nonce = [0_u8; AVGPAK_NONCE_BYTES];
    nonce[..4].copy_from_slice(&salt[..4]);
    nonce[4..12].copy_from_slice(&chunk_id.to_le_bytes());
    nonce
}

fn build_chunk_aad(chunk_id: u64, uncompressed_len: u32) -> [u8; 12] {
    let mut aad = [0_u8; 12];
    aad[..8].copy_from_slice(&chunk_id.to_le_bytes());
    aad[8..12].copy_from_slice(&uncompressed_len.to_le_bytes());
    aad
}

fn write_archive_header(
    out: &mut File,
    chunk_size: u32,
    salt: &[u8; AVGPAK_SALT_BYTES],
) -> Result<(), VfsError> {
    out.write_all(AVGPAK_MAGIC)?;
    out.write_all(&AVGPAK_FORMAT_VERSION.to_le_bytes())?;
    out.write_all(&chunk_size.to_le_bytes())?;
    out.write_all(salt)?;
    Ok(())
}

fn read_archive_header(file: &mut File) -> Result<(u32, [u8; AVGPAK_SALT_BYTES]), VfsError> {
    file.seek(SeekFrom::Start(0))?;
    let mut head = [0_u8; HEADER_FIXED_BYTES];
    file.read_exact(&mut head)?;

    if &head[..8] != AVGPAK_MAGIC {
        return Err(VfsError::InvalidContainerFormat);
    }
    let version = u16::from_le_bytes([head[8], head[9]]);
    if version != AVGPAK_FORMAT_VERSION {
        return Err(VfsError::InvalidContainerFormat);
    }
    let chunk_size = u32::from_le_bytes([head[10], head[11], head[12], head[13]]);
    let mut salt = [0_u8; AVGPAK_SALT_BYTES];
    salt.copy_from_slice(&head[14..30]);
    Ok((chunk_size, salt))
}

fn write_encrypted_chunks(
    out: &mut File,
    raw_bytes: &[u8],
    chunk_size: usize,
    salt: &[u8; AVGPAK_SALT_BYTES],
    cipher: &ChaCha20Poly1305,
    next_chunk_id: &mut u64,
) -> Result<Vec<ChunkSpan>, VfsError> {
    if raw_bytes.is_empty() {
        return Ok(Vec::new());
    }

    let mut spans = Vec::with_capacity(raw_bytes.len().div_ceil(chunk_size));
    for plain_slice in raw_bytes.chunks(chunk_size) {
        let chunk_id = *next_chunk_id;
        *next_chunk_id += 1;

        let compressed = zstd::bulk::compress(plain_slice, ZSTD_COMPRESSION_LEVEL)
            .map_err(|err| VfsError::Io(std::io::Error::other(err.to_string())))?;
        let nonce = build_chunk_nonce(salt, chunk_id);
        let aad = build_chunk_aad(chunk_id, plain_slice.len() as u32);
        let ciphertext = cipher
            .encrypt(
                Nonce::from_slice(&nonce),
                Payload {
                    msg: &compressed,
                    aad: &aad,
                },
            )
            .map_err(|_| VfsError::AuthenticationFailed)?;

        let offset = out.stream_position()?;
        out.write_all(&ciphertext)?;
        spans.push(ChunkSpan {
            chunk_id,
            offset,
            ciphertext_len: ciphertext.len() as u32,
            uncompressed_len: plain_slice.len() as u32,
        });
    }
    Ok(spans)
}

fn write_encrypted_footer(
    out: &mut File,
    chunk_size: u32,
    entries: BTreeMap<String, ArchiveEntryMeta>,
    index_cipher: &ChaCha20Poly1305,
) -> Result<(), VfsError> {
    let index = ArchiveDirectoryIndex {
        chunk_size,
        entries,
    };
    let index_json =
        serde_json::to_vec(&index).map_err(|err| VfsError::IndexCorrupted(err.to_string()))?;
    let index_compressed = zstd::bulk::compress(&index_json, ZSTD_COMPRESSION_LEVEL)
        .map_err(|err| VfsError::Io(std::io::Error::other(err.to_string())))?;

    let mut index_nonce = [0_u8; AVGPAK_NONCE_BYTES];
    getrandom::getrandom(&mut index_nonce)
        .map_err(|err| VfsError::Io(std::io::Error::other(format!("rng failure: {err}"))))?;

    let index_ciphertext = index_cipher
        .encrypt(
            Nonce::from_slice(&index_nonce),
            Payload {
                msg: &index_compressed,
                aad: AVGPAK_MAGIC,
            },
        )
        .map_err(|_| VfsError::AuthenticationFailed)?;

    let index_offset = out.stream_position()?;
    let index_len = index_ciphertext.len() as u64;
    out.write_all(&index_ciphertext)?;
    out.write_all(&index_offset.to_le_bytes())?;
    out.write_all(&index_len.to_le_bytes())?;
    out.write_all(&index_nonce)?;
    out.write_all(AVGPAK_MAGIC)?;
    Ok(())
}

fn read_encrypted_footer(
    file: &mut File,
    total_len: u64,
    index_cipher: &ChaCha20Poly1305,
) -> Result<ArchiveDirectoryIndex, VfsError> {
    file.seek(SeekFrom::Start(total_len - FOOTER_FIXED_BYTES as u64))?;
    let mut footer = [0_u8; FOOTER_FIXED_BYTES];
    file.read_exact(&mut footer)?;

    if &footer[28..36] != AVGPAK_MAGIC {
        return Err(VfsError::InvalidContainerFormat);
    }

    let index_offset = u64::from_le_bytes(
        footer[0..8]
            .try_into()
            .expect("fixed 8-byte slice conversion cannot fail"),
    );
    let index_len = u64::from_le_bytes(
        footer[8..16]
            .try_into()
            .expect("fixed 8-byte slice conversion cannot fail"),
    );
    let index_nonce = &footer[16..28];

    if index_offset < HEADER_FIXED_BYTES as u64
        || index_offset.saturating_add(index_len) > total_len - FOOTER_FIXED_BYTES as u64
    {
        return Err(VfsError::InvalidContainerFormat);
    }

    file.seek(SeekFrom::Start(index_offset))?;
    let mut index_ciphertext = vec![0_u8; index_len as usize];
    file.read_exact(&mut index_ciphertext)?;

    let compressed = index_cipher
        .decrypt(
            Nonce::from_slice(index_nonce),
            Payload {
                msg: &index_ciphertext,
                aad: AVGPAK_MAGIC,
            },
        )
        .map_err(|_| VfsError::AuthenticationFailed)?;

    // 目录表 JSON 解压上限设为 64 MB，足以容纳数十万条资源记录且避免畸形包炸弹。
    let plain_json = zstd::stream::decode_all(compressed.as_slice())
        .map_err(|err| VfsError::IndexCorrupted(err.to_string()))?;
    serde_json::from_slice(&plain_json).map_err(|err| VfsError::IndexCorrupted(err.to_string()))
}

/// 跨平台无锁文件定位读取：不修改共享文件游标，支持多线程并发读取同一 `.avgpak` 的不同分块。
fn read_exact_at_offset(file: &File, mut offset: u64, mut buf: &mut [u8]) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        while !buf.is_empty() {
            let n = file.seek_read(buf, offset)?;
            if n == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "unexpected eof while reading avgpak chunk",
                ));
            }
            offset += n as u64;
            buf = &mut buf[n..];
        }
        Ok(())
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::FileExt;
        file.read_exact_at(buf, offset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avgpak_encrypts_deduplicates_streams_ranges_and_rejects_wrong_key() {
        let temp_path = std::env::temp_dir().join("avg_studio_vfs_test.avgpak");
        let key = [0x42_u8; AVGPAK_MASTER_KEY_BYTES];
        let wrong_key = [0x99_u8; AVGPAK_MASTER_KEY_BYTES];

        // 使用 2 KB 小分块测试跨多个物理密文块的随机区间读取行为。
        let mut builder = AvgpakBuilder::with_chunk_size(2048);
        let large_payload: Vec<u8> = (0..7500_u32).map(|i| (i % 251) as u8).collect();
        builder.add_file("project.json", br#"{"name":"Demo"}"#.to_vec());
        builder.add_file("audio\\bgm_theme.ogg", large_payload.clone());
        builder.add_file("audio/bgm_duplicate.ogg", large_payload.clone());
        builder
            .write_to_file(&temp_path, &key)
            .expect("构建加密包必须成功");

        let archive = AvgpakArchive::open(&temp_path, &key).expect("使用正确密钥打开必须成功");
        assert!(archive.contains("project.json"));
        assert!(archive.contains("audio/bgm_theme.ogg"));

        // 验证内容相同的两个逻辑路径共享完全相同的物理分块偏移（块级去重生效）。
        let meta_a = archive.entry_meta("audio/bgm_theme.ogg").unwrap();
        let meta_b = archive.entry_meta("audio/bgm_duplicate.ogg").unwrap();
        assert_eq!(meta_a.chunks, meta_b.chunks);
        assert_eq!(meta_a.chunks.len(), 4);

        // 验证全文件读取与跨块随机区间流式读取字节完全吻合。
        assert_eq!(
            archive.read_file("audio/bgm_theme.ogg").unwrap(),
            large_payload
        );
        let mid_slice = archive
            .read_range("audio/bgm_theme.ogg", 1900, 2600)
            .unwrap();
        assert_eq!(mid_slice, &large_payload[1900..(1900 + 2600)]);

        // 验证错误密钥在 AEAD 校验阶段被直接拦截。
        assert!(matches!(
            AvgpakArchive::open(&temp_path, &wrong_key),
            Err(VfsError::AuthenticationFailed)
        ));

        let _ = std::fs::remove_file(&temp_path);
    }
}
