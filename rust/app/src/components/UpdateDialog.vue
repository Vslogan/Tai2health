<script setup lang="ts">
// 有新版本: what is new in it, and where to get it. Tai never updates itself. Opened by lib/update.ts.
import { computed, ref } from "vue";
import { lang, t } from "../i18n";
import { api } from "../lib/api";
import { releaseNotes } from "../lib/notes";
import { fail, state } from "../lib/store";
import { updateReq } from "../lib/update";
import { Button, Dialog } from "./ui";

const u = updateReq.value!;
const open = ref(true);
const notes = computed(() => releaseNotes(u.notes, lang.value));

const visit = (url: string) => api.openUrl(url).catch(fail);
function download() {
  open.value = false;
  void visit(u.url);
}
async function skip() {
  try {
    await api.skipUpdate(u.version);
    if (state.update?.version === u.version) state.update = null;
    open.value = false;
  } catch (e) {
    fail(e);
  }
}
function onClosed() {
  // let the leave transition play before App.vue unmounts us
  setTimeout(() => (updateReq.value = null), 140);
}
</script>

<template>
  <Dialog v-model:open="open" :title="t('set.update.found', { v: u.version })" :description="t('update.current', { v: u.current })" :width="460" @close="onClosed">
    <!-- focusable: the arrow keys scroll it -->
    <div class="notes" tabindex="0" role="document">
      <component :is="b.kind === 'h' ? 'h3' : 'p'" v-for="(b, i) in notes" :key="i" :class="[b.kind, { sub: b.sub }]">
        <template v-for="(x, j) in b.text" :key="j">
          <span v-if="x.url" class="lnk" role="link" tabindex="0" :title="x.url" @click="visit(x.url)" @keydown.enter="visit(x.url)">{{ x.t }}</span>
          <code v-else-if="x.code">{{ x.t }}</code>
          <b v-else-if="x.b">{{ x.t }}</b>
          <template v-else>{{ x.t }}</template>
        </template>
      </component>
      <p v-if="!notes.length" class="p">{{ t("update.noNotes") }}</p>
    </div>
    <template #footer>
      <Button v-if="!u.skipped" variant="ghost" @click="skip">{{ t("update.skip") }}</Button>
      <Button variant="primary" icon="external" @click="download">{{ t("set.update.download") }}</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.notes {
  max-height: 380px;
  overflow-y: auto;
  outline: none;
  font-size: var(--fs-base);
  line-height: 1.6;
  color: var(--foreground);
  overflow-wrap: anywhere;
  user-select: text;
}
.h {
  margin: 14px 0 4px;
  font-size: var(--fs-section);
  font-weight: 600;
}
.h:first-child {
  margin-top: 0;
}
.p,
.li {
  margin: 0 0 6px;
}
.li {
  position: relative;
  padding-left: 14px;
}
.li::before {
  content: "";
  position: absolute;
  left: 3px;
  top: 0.7em;
  width: 4px;
  height: 4px;
  border-radius: 50%;
  background: var(--subtle-foreground);
}
.p.sub {
  padding-left: 14px;
  color: var(--muted-foreground);
}
.li.sub {
  margin-left: 14px;
}
b {
  font-weight: 600;
}
code {
  font-family: var(--font-mono);
  font-size: var(--fs-sm);
}
.lnk {
  color: var(--primary-text);
  cursor: pointer;
}
.lnk:hover,
.lnk:focus-visible {
  text-decoration: underline;
}
</style>
