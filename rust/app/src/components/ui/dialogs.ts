// The dialogs that are open, the one on top last. Kept by Dialog.vue.
import { shallowReactive } from "vue";

export const openDialogs = shallowReactive<symbol[]>([]);
/** Dropdowns and the like that are open. They take keys before a dialog does. */
export const openPopovers = shallowReactive(new Set<symbol>());
