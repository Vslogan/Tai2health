<script setup lang="ts">
import TopBar from "./components/TopBar.vue";
import Overlay from "./components/Overlay.vue";
import LegacyImport from "./components/LegacyImport.vue";
import NewCategoryHost from "./components/NewCategoryHost.vue";
import MergeDialog from "./components/MergeDialog.vue";
import ReminderDialog from "./components/ReminderDialog.vue";
import UpdateDialog from "./components/UpdateDialog.vue";
import { isTauri } from "./lib/api";
import { mergeReq } from "./lib/mergeApps";
import { reminderReq } from "./lib/reminders";
import { watchTitleNotice } from "./lib/titles";
import { updateReq, watchUpdates } from "./lib/update";
import { computed, ref, watch } from "vue";
import { useRoute, useRouter } from "vue-router";

// The page scroller is .content (not the window), so vue-router's scrollBehavior cannot reset it.
// Reset it on a page change, before the new page mounts (Settings then jumps to its #section).
const content = ref<HTMLElement | null>(null);
// One-screen pages (route meta.fit) get no reserved scrollbar gutter: otherwise their right margin is 8 px wider than
// the left one. They still scroll (scrollbar only when needed) if the window is shorter than their minimum height.
const route = useRoute();
if (isTauri) {
  watchTitleNotice(useRouter());
  watchUpdates();
}
const fit = computed(() => !!route.meta.fit);
watch(
  () => route.path,
  () => {
    if (content.value) content.value.scrollTop = 0;
  },
);
</script>

<template>
  <div class="shell">
    <TopBar />
    <main ref="content" class="content" :class="{ fit }">
      <router-view v-slot="{ Component, route }">
        <!-- keyed by path: query-only changes (?p=&d=, ?k=) update the page in place instead of remounting it.
             No leave transition: it would leave the top bar without the page's title and period controls until it ends. -->
        <component :is="Component" :key="route.path" class="page-in" />
      </router-view>
    </main>
    <Overlay />
    <LegacyImport />
    <NewCategoryHost />
    <ReminderDialog v-if="reminderReq" />
    <MergeDialog v-if="mergeReq" />
    <UpdateDialog v-if="updateReq" :key="updateReq.version" />
  </div>
</template>

<style scoped>
.shell {
  display: flex;
  flex-direction: column;
  height: 100%;
}
.content {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overflow-x: hidden;
  scrollbar-gutter: stable;
}
.content.fit {
  scrollbar-gutter: auto;
}
</style>
