// 导入数据: the one LegacyImport dialog (mounted in App.vue) is opened from here — automatically at start-up or
// from Settings › 数据.
import { reactive } from "vue";

export const legacyDialog = reactive({
  /** Bumped to ask the dialog to open; `manual` = opened by the user (scan regardless of marker / fresh). */
  req: 0,
  manual: false,
  /** Shown now, or not yet decided whether to show it at start-up. */
  busy: true,
});

/** Open the import dialog from anywhere (Settings › 数据 › 导入数据). */
export function openLegacyImport() {
  legacyDialog.manual = true;
  legacyDialog.req++;
}
