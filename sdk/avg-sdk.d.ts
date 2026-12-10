/**
 * AVG Studio 扩展开发套件（Extension SDK）公开 TypeScript 类型契约。
 * 严禁扩展反向依赖引擎内部模块，所有跨边界交互均通过本契约进行。
 */

export type SystemSlotId =
  | "internal.system.loading"
  | "internal.system.title"
  | "internal.system.toolbar"
  | "internal.system.save"
  | "internal.system.load"
  | "internal.system.settings"
  | "internal.system.history"
  | "internal.system.gallery"
  | "internal.system.choice"
  | "internal.system.input"
  | "internal.system.message";

export type SteamFailureReason = "unavailable" | "invalid" | "failed";

export interface SteamCallResult {
  readonly ok: boolean;
  readonly reason?: SteamFailureReason;
  readonly message?: string;
}

/** Steam 商业发行契约：在编辑器预览、网页试玩版或离线环境下永不抛错，统一返回 unavailable。 */
export interface SteamApi {
  unlockAchievement(achievementId: string): SteamCallResult;
  setStatInt(statKey: string, value: number): SteamCallResult;
  syncCloudSave(slotIndex: number): SteamCallResult;
  triggerScreenshot(): SteamCallResult;
  isOverlayActive(): boolean;
}

export interface ExtensionManifestContract {
  /** 扩展全局唯一标识，必须包含点号（如 `author.phone-chat`），严禁以 `internal.` 开头。 */
  id: string;
  version: string;
  sdk_version: string;
  implements_slots?: SystemSlotId[];
  actions?: Array<{
    action_id: string;
    label_i18n_key: string;
    default_keys: string[];
  }>;
  blocks?: Array<{
    block_type: string;
    label_i18n_key: string;
  }>;
  methods?: string[];
  i18n?: Record<string, Record<string, string>>;
}

export interface ExtensionContext {
  readonly locale: string;
  t(key: string): string;
  readonly steam: SteamApi;
  getSaveSlice<T = Record<string, unknown>>(): T;
  setSaveSlice(value: Record<string, unknown>): void;
}
