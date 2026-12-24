// The dialog about a newer version (mounted in App.vue). It opens by itself once for each version, when the window is on
// the screen; later from 设置 › 关于. Checking after the start is off by default: Tai asks about that once.
import { computed, ref, watch } from "vue";
import { openDialogs, openPopovers } from "../components/ui/dialogs";
import { t } from "../i18n";
import { api, type Update } from "./api";
import { logError } from "./errlog";
import { legacyDialog } from "./legacy";
import { fail, onScreen, state, toast, toastAction, undoToast } from "./store";
import { menu } from "./ui";

/** The version the dialog is about, while it is open. */
export const updateReq = ref<Update | null>(null);
/** What the dot on 设置 is about: a skipped version has none, also when 检查更新 has found it again. */
export const updateNews = computed(() => (state.update?.skipped ? null : state.update));
/** The user asked for the check that found it: the dialog opens even if it was open before. */
const wanted = ref(false);

export function openUpdate(u: Update) {
  wanted.value = false;
  updateReq.value = u;
  if (u.told) return;
  if (state.update?.version === u.version) state.update.told = true;
  api.updateTold(u.version).catch((e) => logError("update told", e));
}

/** Ask GitHub now and show what is new, once no other dialog is open; false = up to date. `again`: also a version that was
 *  shown or skipped before. */
export async function checkNow(again = true): Promise<boolean> {
  const u = await api.checkUpdate();
  state.update = u;
  wanted.value = again && !!u && u.version !== updateReq.value?.version;
  return !!u;
}

export async function setUpdateCheck(on: boolean) {
  await api.setUpdateCheck(on);
  if (state.config) state.config.General.CheckUpdateOnStart = on;
}

async function turnOn() {
  await setUpdateCheck(true);
  try {
    if (!(await checkNow(false))) toast(t("set.update.latest"));
  } catch {
    // Not what the user asked for, and logged by the shell. The next start tries again.
  }
}

export function watchUpdates() {
  // Never over another dialog: it may hold unsaved input, or a question that Enter answers. Nor over a menu, which would
  // still take the keys.
  const free = () => onScreen.value && !legacyDialog.busy && !openDialogs.length && !openPopovers.size && !menu.value && !updateReq.value;
  // Without notes it is what an older Tai has found: they come with the next check.
  const unread = () => !!updateNews.value?.notes && !updateNews.value.told;
  let timer: ReturnType<typeof setTimeout> | undefined;
  watch(
    () => free() && (wanted.value || unread()),
    (due) => {
      clearTimeout(timer);
      // Not at once: a dialog closes for a moment when it lets another one ask something.
      if (due) timer = setTimeout(() => state.update && openUpdate(state.update), 300);
    },
    { immediate: true },
  );

  let asked = false;
  watch(
    () => {
      const c = state.config;
      if (!c || c.General.CheckUpdateOnStart) return false;
      // The notice about window titles comes first; the shell then keeps this question for the next start.
      const notice = c.Behavior.IsWindowTitleEnabled && !c.Behavior.IsTitleNoticeShown;
      return !notice && !undoToast.value && free();
    },
    async (due) => {
      if (!due || asked) return;
      asked = true;
      try {
        if (await api.askUpdateCheck()) toastAction(t("update.ask"), t("update.ask.on"), () => turnOn().catch(fail), true);
      } catch (e) {
        logError("update question", e);
      }
    },
    { immediate: true },
  );
}
