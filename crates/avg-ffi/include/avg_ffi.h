#ifndef AVG_FFI_H
#define AVG_FFI_H

#ifdef __cplusplus
extern "C" {
#endif

// 由 Rust 公用核心导出的不透明 Studio 实例句柄
typedef struct AvgStudioHandle AvgStudioHandle;

AvgStudioHandle* avg_studio_create(void);
void avg_studio_destroy(AvgStudioHandle* handle);

char* avg_studio_current_locale(const AvgStudioHandle* handle);
char* avg_studio_translate(const AvgStudioHandle* handle, const char* key_utf8);
char* avg_studio_dispatch_command_json(AvgStudioHandle* handle, const char* command_json_utf8);
char* avg_studio_snapshot_json(const AvgStudioHandle* handle);

void avg_string_free(char* ptr);

#ifdef __cplusplus
}
#endif

#endif // AVG_FFI_H
