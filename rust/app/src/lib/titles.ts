// Window titles: nothing is recorded before the user was told. The notice waits for the window to be on the screen (an
// autostart begins in the tray) and for the import dialog of a first start.
import { watch } from "vue";
import type { Router } from "vue-router";
import { t } from "../i18n";
import { api } from "./api";
import { legacyDialog } from "./legacy";
import { fail, onScreen, state, toastAction } from "./store";

export function watchTitleNotice(router: Router) {
  let telling = false;
  watch(
    () => {
      const b = state.config?.Behavior;
      return !!b && b.IsWindowTitleEnabled && !b.IsTitleNoticeShown && onScreen.value && !legacyDialog.busy;
    },
    async (due) => {
      if (!due || telling) return;
      telling = true;
      toastAction(t("titles.notice"), t("apps.toSettings"), () => void router.push("/settings#titles"), true);
      try {
        state.config = await api.titleNoticeShown();
      } catch (e) {
        fail(e);
      } finally {
        telling = false;
      }
    },
    { immediate: true },
  );
}
