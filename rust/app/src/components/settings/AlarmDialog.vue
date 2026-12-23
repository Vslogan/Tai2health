<script setup lang="ts">
// 定时闹钟的设置窗口（2.0.3）。
//
// 与健康提醒分节存放（配置里的 `Alarm`），只借同一套弹层窗口：cron 由后端解析，
// 这里每改一次就调 `alarm_hint` 让用户看见「下次」是什么时候，写错了当场说人话。
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { api, isTauri, type Alarm, type AlarmItem } from "../../lib/api";
import { toast } from "../../lib/store";
import { Button, Dialog, IconButton, Input, Switch } from "../ui";
import Icon from "../Icon.vue";

const props = defineProps<{ alarm: Alarm }>();
const open = defineModel<boolean>("open", { required: true });

const a = computed(() => props.alarm);

const PRESETS: { label: string; cron: string; ahead: number; action: string }[] = [
  { label: "每天 12:00", cron: "0 12 * * *", ahead: 5, action: "auto" },
  { label: "工作日 09:00", cron: "0 9 * * 1-5", ahead: 10, action: "auto" },
  { label: "每小时整点", cron: "0 * * * *", ahead: 0, action: "auto" },
  { label: "每 25 分钟", cron: "*/25 * * * *", ahead: 0, action: "auto" },
  { label: "每天 18:30（必须点掉）", cron: "30 18 * * *", ahead: 10, action: "manual" },
];

const FORMS: { value: string; label: string }[] = [
  { value: "card", label: "卡片" },
  { value: "banner", label: "横幅" },
  { value: "sheet", label: "遮罩" },
  { value: "os", label: "系统通知" },
];
const ANCHORS: Record<string, string> = {
  "top-left": "左上",
  top: "上边居中",
  "top-right": "右上",
  left: "左边居中",
  center: "屏幕正中",
  right: "右边居中",
  "bottom-left": "左下",
  bottom: "下边居中",
  "bottom-right": "右下",
  mouse: "跟随鼠标",
};

function blank(): AlarmItem {
  return { Name: "", Cron: "0 12 * * *", Ahead: 5, Action: "auto", IsEnabled: true };
}
function add(p?: { label: string; cron: string; ahead: number; action: string }) {
  if (a.value.Items.length >= 20) return toast("最多 20 条，够用了", "error");
  const it = blank();
  if (p) {
    it.Name = p.label === p.cron ? "" : p.label;
    it.Cron = p.cron;
    it.Ahead = p.ahead;
    it.Action = p.action;
  }
  a.value.Items.push(it);
  refresh();
}
function drop(i: number) {
  a.value.Items.splice(i, 1);
  hints.value = {};
  refresh();
}

// ---------------------------------------------------------------- cron 校验
const hints = ref<Record<number, string>>({});
const bad = computed(() => Object.values(hints.value).filter((h) => h.startsWith("无法解析")).length);
let timer: number | undefined;
/** 已经生效（保存过）的下一次时刻：`alarm_status()` 读的是磁盘上那份配置。 */
const live = ref<Record<number, string>>({});

function check() {
  if (!isTauri) return;
  window.clearTimeout(timer);
  timer = window.setTimeout(async () => {
    for (let k = 0; k < a.value.Items.length; k++) {
      const cron = a.value.Items[k]?.Cron ?? "";
      if (!cron.trim()) {
        hints.value[k] = "";
        continue;
      }
      try {
        hints.value[k] = await api.alarmHint(cron);
      } catch (e) {
        hints.value[k] = `无法解析：${typeof e === "string" ? e : ""}`;
      }
    }
    try {
      const rows = await api.alarmStatus();
      const map: Record<number, string> = {};
      for (const r of rows) map[r.idx] = r.next ?? "不会触发";
      live.value = map;
    } catch {
      live.value = {};
    }
  }, 320);
}

async function preview(i: number) {
  if (!isTauri) return toast("请在桌面版里预览", "error");
  const ok = await api.alarmPreview(i).catch(() => false);
  toast(
    ok ? "已按保存的样式弹出一条预览" : "预览用的是已保存那份配置：这条还没存上（离开本窗口后会自动保存）",
    ok ? "info" : "error",
  );
}

function clamp(n: number | string, lo: number, hi: number): number {
  const v = Math.round(Number(n));
  return Number.isFinite(v) ? Math.min(hi, Math.max(lo, v)) : lo;
}
watch(open, (v) => {
  if (v) refresh();
});

async function refresh() {
  if (!isTauri) return;
  check();
}

onBeforeUnmount(() => {
  window.clearTimeout(timer);
});
</script>

<template>
  <Dialog v-model:open="open" title="定时闹钟" :width="700" description="按 cron 到点弹一条：可以提前挂一个倒计时卡片，也可以到点必须点掉。">
    <div class="top">
      <label class="sw">
        <span>启用闹钟</span>
        <Switch size="sm" v-model="a.IsEnabled" />
      </label>
      <span class="grow" />
      <span v-if="bad" class="warn">{{ bad }} 条 cron 看不懂</span>
    </div>

    <div class="presets">
      <span class="lbl">常见：</span>
      <button v-for="p in PRESETS" :key="p.cron + p.action" class="pre" @click="add(p)">{{ p.label }}</button>
      <button class="pre more" @click="add()">自己写…</button>
    </div>

    <div v-if="!a.Items.length" class="empty">
      <Icon name="clock" :size="20" />
      <span>还没有闹钟。点上面任意一个常见形状，或「自己写…」。</span>
    </div>

    <div v-else class="list">
      <div v-for="(it, i) in a.Items" :key="i" class="item" :class="{ off: !it.IsEnabled }">
        <div class="ir">
          <Switch size="sm" :model-value="it.IsEnabled" @change="(v: boolean) => (it.IsEnabled = v)" />
          <Input class="nm" size="sm" placeholder="叫什么（留空显示 cron）" :model-value="it.Name" @update:model-value="(v: any) => ((it.Name = String(v)), check())" />
          <select class="sel" :value="it.Action" @change="it.Action = ($event.target as HTMLSelectElement).value">
            <option value="auto">到点自动消失</option>
            <option value="manual">必须手动点掉</option>
          </select>
          <IconButton icon="x" size="sm" title="删除这条" @click="drop(i)" />
        </div>
        <div class="ir">
          <Input
            class="cron"
            size="sm"
            placeholder="分 时 日 月 周，如 0 12 * * *"
            :model-value="it.Cron"
            @update:model-value="(v: any) => ((it.Cron = String(v)), check())"
          />
          <label class="fld">
            <span>提前</span>
            <Input
              class="num"
              type="number"
              size="sm"
              :model-value="it.Ahead"
              @update:model-value="(v: any) => (it.Ahead = clamp(v, 0, 720))"
            />
            <em>分钟出倒计时</em>
          </label>
        </div>
        <div class="ir">
          <span class="hint" :class="{ err: hints[i]?.startsWith('无法解析') }">{{ hints[i] || " " }}</span>
          <span v-if="live[i]" class="live">生效中 {{ live[i] }}</span>
          <Button size="sm" variant="ghost" icon="bell" @click="preview(i)">试一下</Button>
        </div>
      </div>
    </div>

    <div class="styles">
      <div class="col">
        <div class="lbl">到点那条长什么样</div>
        <div class="pills">
          <button v-for="f in FORMS" :key="f.value" class="pill" :class="{ on: a.Style.Form === f.value }" @click="a.Style.Form = f.value">
            {{ f.label }}
          </button>
        </div>
        <p class="mini">
          选「系统通知」时如果系统不接（通知被关了），会自动退回卡片，不会没声。选「遮罩」会盖住整个工作区。
        </p>
        <div class="grid">
          <label>
            <span>位置</span>
            <select class="sel" v-model="a.Style.Anchor">
              <option v-for="(v, k) in ANCHORS" :key="k" :value="k">{{ v }}</option>
            </select>
          </label>
          <label>
            <span>自动消失</span>
            <Input
              class="num"
              type="number"
              size="sm"
              :model-value="a.Style.Seconds"
              @update:model-value="(v: any) => (a.Style.Seconds = clamp(v, 0, 600))"
            />
            <em>秒（0=不消失）</em>
          </label>
          <label class="sw2">
            <span>出声</span>
            <Switch size="sm" v-model="a.Style.Bell" />
          </label>
        </div>
      </div>

      <div class="col">
        <div class="lbl">倒计时卡片</div>
        <div class="grid">
          <label>
            <span>位置</span>
            <select class="sel" v-model="a.Card.Anchor">
              <option v-for="(v, k) in ANCHORS" :key="k" :value="k">{{ v }}</option>
            </select>
          </label>
          <label>
            <span>宽</span>
            <Input class="num" type="number" size="sm" :model-value="a.Card.Width" @update:model-value="(v: any) => (a.Card.Width = clamp(v, 0, 900))" />
            <em>px</em>
          </label>
          <label>
            <span>高</span>
            <Input class="num" type="number" size="sm" :model-value="a.Card.Height" @update:model-value="(v: any) => (a.Card.Height = clamp(v, 0, 900))" />
            <em>px</em>
          </label>
          <label class="sw2">
            <span>置顶</span>
            <Switch size="sm" v-model="a.Card.AlwaysOnTop" />
          </label>
        </div>
        <p class="mini">
          卡片常驻到点为止，上面一个大数字本地走秒；点 ✕ 只是这次不收卡片（到点照常响），点「安静到下次」则本次连响一起静音。
          多条闹钟同时接近时，只显示最接近的那一条；同一分钟一起到点会合成一条。
        </p>
      </div>
    </div>

    <template #footer>
      <span class="mini">cron 按本机时间算，支持 <code>* , - /</code> 与英文名（mon、jan…）。改动随设置自动保存。</span>
      <Button size="sm" @click="open = false">完成</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.top {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 10px;
}
.grow {
  flex: 1;
}
.warn {
  font-size: var(--fs-xs);
  color: var(--destructive);
}
.sw,
.sw2 {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: var(--fs-sm);
}
.sw2 > span {
  flex: 1;
}
.presets {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
  margin-bottom: 10px;
}
.lbl {
  font-size: var(--fs-xs);
  font-weight: 600;
  color: var(--muted-foreground);
}
.pre {
  font: inherit;
  font-size: var(--fs-xs);
  color: var(--foreground);
  background: var(--muted);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 3px 10px;
  cursor: pointer;
}
.pre:hover {
  border-color: var(--primary);
}
.pre.more {
  border-style: dashed;
}
.empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 22px;
  border: 1px dashed var(--border);
  border-radius: var(--radius-md);
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  margin-bottom: 12px;
}
.list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin-bottom: 14px;
}
.item {
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 8px 10px;
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.item.off {
  opacity: 0.6;
}
.ir {
  display: flex;
  align-items: center;
  gap: 8px;
}
.nm {
  flex: 1;
  min-width: 0;
}
.cron {
  flex: 1;
  min-width: 0;
  font-family: var(--font-mono, ui-monospace, monospace);
}
.sel {
  height: 26px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--card);
  color: var(--foreground);
  font-size: var(--fs-xs);
  padding: 0 6px;
  max-width: 150px;
}
.fld {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: var(--fs-xs);
  white-space: nowrap;
}
.fld em {
  font-style: normal;
  color: var(--muted-foreground);
}
.num {
  width: 58px;
  flex: none;
}
.num :deep(input) {
  text-align: right;
}
.hint {
  flex: 1;
  min-width: 0;
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.hint.err {
  color: var(--destructive);
}
.live {
  flex: none;
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 1px 8px;
}
.styles {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 16px;
  align-items: start;
}
.col {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}
.pills {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
.pill {
  font: inherit;
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  background: var(--muted);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 3px 10px;
  cursor: pointer;
}
.pill.on {
  color: var(--primary-text);
  background: var(--primary);
  border-color: transparent;
}
.grid {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.grid label {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: var(--fs-xs);
}
.grid label > span:first-child {
  width: 62px;
  flex: none;
  color: var(--muted-foreground);
}
.grid em {
  font-style: normal;
  color: var(--muted-foreground);
}
.mini {
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
}
code {
  font-family: var(--font-mono, ui-monospace, monospace);
  background: var(--muted);
  border-radius: 3px;
  padding: 0 3px;
}
</style>
