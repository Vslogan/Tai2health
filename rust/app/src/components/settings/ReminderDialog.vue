<script setup lang="ts">
// 健康提醒的设置窗口（2.0.2）。
//
// 三个页签：规则（什么时候说）、样式（长什么样、待在哪）、安静（勿扰与今天的记录）。
// 所有改动都写在 `cfg.Reminders` 上，跟着设置页的「保存设置」一起落盘 —— 这里只负责让你看懂自己在改什么。
import { computed, onBeforeUnmount, ref, watch } from "vue";
import {
  api,
  isTauri,
  type ReminderFired,
  type ReminderRule,
  type ReminderRules,
  type ReminderStatus,
  type ReminderStyle,
  type Reminders,
} from "../../lib/api";
import { toast } from "../../lib/store";
import { Button, Dialog, IconButton, Input, Segmented, Switch } from "../ui";

const props = defineProps<{ reminders: Reminders }>();
const open = defineModel<boolean>("open", { required: true });

const r = computed(() => props.reminders);
const tab = ref<"rules" | "style" | "quiet">("rules");

// ---------------------------------------------------------------- 规则表
interface Meta {
  key: keyof ReminderRules;
  /** 引擎里用的 id（提醒记录、稍后再说都用它）。 */
  id: string;
  name: string;
  desc: string;
  /** 主阈值怎么问。 */
  ask: string;
  unit: string;
  /** 这条要不要「间隔 / 再次提醒」两个框。 */
  gap: boolean;
  every: boolean;
  /** late 的主阈值按一天里的时刻来调（背后仍是分钟）。 */
  clock?: boolean;
}
const META: Meta[] = [
  { key: "Sedentary", id: "sedentary", name: "久坐", desc: "连续坐在电脑前多久后提醒你起身", ask: "连续多久后提醒", unit: "分钟", gap: true, every: true },
  { key: "Stand", id: "stand", name: "起身走走", desc: "比久坐更长的第二个提醒，措辞不一样", ask: "连续多久后提醒", unit: "分钟", gap: true, every: true },
  { key: "Eyes", id: "eyes", name: "远眺", desc: "20-20-20：每满一段时间看 6 米外 20 秒", ask: "每隔多久", unit: "分钟", gap: false, every: true },
  { key: "Typing", id: "typing", name: "连续打字", desc: "手一直不停就提醒歇歇手腕（需要键盘钩子，只记按键次数，不记内容）", ask: "不间断敲多久", unit: "分钟", gap: true, every: true },
  { key: "Appdrift", id: "appdrift", name: "注意力涣散", desc: "同一个应用待太久，或 15 分钟内来回切换太多次", ask: "同一应用待多久", unit: "分钟", gap: false, every: true },
  { key: "Back", id: "back", name: "回来播报", desc: "离开一段时间后回来，告诉你刚才离开了多久", ask: "离开至少多久才播", unit: "分钟", gap: false, every: false },
  { key: "Water", id: "water", name: "喝水", desc: "定时提醒你补点水", ask: "每隔多久", unit: "分钟", gap: false, every: true },
  { key: "Late", id: "late", name: "夜深了", desc: "过了某个点还在用，劝你去睡（一天最多一次）", ask: "从几点开始管", unit: "", gap: false, every: false, clock: true },
];

const ONESHOT = new Set(["back", "late"]);

function rule(m: Meta): ReminderRule {
  return r.value.Rules[m.key];
}
/** 规则没有单独样式时显示的全局值。 */
function effective(m: Meta): ReminderStyle {
  return rule(m).Style ?? r.value.Style;
}
function formText(s: ReminderStyle): string {
  return { banner: "横幅", card: "卡片", sheet: "遮罩", os: "系统通知" }[s.Form] ?? s.Form;
}
function anchorText(s: ReminderStyle): string {
  return ANCHOR_LABELS[s.Anchor] ?? s.Anchor;
}

// ---------------------------------------------------------------- 样式页
const FORMS: { value: string; label: string }[] = [
  { value: "banner", label: "横幅（不抢焦点）" },
  { value: "card", label: "卡片（带按钮）" },
  { value: "sheet", label: "遮罩（盖住屏幕）" },
  { value: "os", label: "系统通知" },
];
const ANCHORS = [
  "top-left",
  "top",
  "top-right",
  "left",
  "center",
  "right",
  "bottom-left",
  "bottom",
  "bottom-right",
  "mouse",
  "custom",
];
const ANCHOR_LABELS: Record<string, string> = {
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
  custom: "自定义（按左上角坐标）",
};
const SOUNDS: { value: string; label: string }[] = [
  { value: "none", label: "不出声" },
  { value: "chime", label: "系统提示音" },
  { value: "soft", label: "轻一点的提示" },
  { value: "custom", label: "自己的音频文件" },
];

/** 样式页正在编辑谁：`global` 或某条规则的 id。 */
const target = ref<string>("global");
const editing = computed<ReminderStyle>(() =>
  target.value === "global" ? r.value.Style : (ruleById(target.value)?.Style ?? r.value.Style),
);
function ruleById(id: string): ReminderRule | undefined {
  const m = META.find((x) => x.id === id);
  return m ? rule(m) : undefined;
}
const hasOwn = computed(() => target.value !== "global" && !!ruleById(target.value)?.Style);

/** 选了一条没自定义样式的规则：先把全局那套复制过去，改的就是它自己的。 */
function pickTarget(v: string | number) {
  const id = String(v);
  target.value = id;
  if (id === "global") return;
  const one = ruleById(id);
  if (one && !one.Style) one.Style = { ...r.value.Style };
}
function followGlobal() {
  const one = ruleById(target.value);
  if (one) one.Style = null;
  toast("该规则已改为跟随全局样式");
}
function resetStyle() {
  r.value.Style = defaultStyle();
  toast("已恢复默认样式");
}
function defaultStyle(): ReminderStyle {
  return {
    Form: "banner",
    Anchor: "top-right",
    MarginX: 16,
    MarginY: 16,
    Width: 392,
    Height: 148,
    Seconds: 25,
    Opacity: 0.96,
    Bell: true,
    Sound: "chime",
    SoundFile: "",
    AlwaysOnTop: true,
    ShowProgress: true,
    Hard: false,
  };
}
/** 遮罩才有硬模式；系统通知才有意义的位置/尺寸说明由后端忽略。 */
const isSheet = computed(() => editing.value.Form === "sheet");
const isOs = computed(() => editing.value.Form === "os");
const anchorOptions = computed(() => (isSheet.value ? ANCHORS.filter((a) => a === "center") : ANCHORS));
watch(isSheet, (v) => {
  if (v) editing.value.Anchor = "center";
});

async function preview() {
  if (!isTauri) return toast("请在桌面版里预览", "error");
  editing.value.Opacity = clampOpacity(editing.value.Opacity);
  const ok = await api.reminderPreview({ ...editing.value }).catch(() => false);
  toast(ok ? "已按现在的样式弹出一条示例" : "没弹出来：提醒总开关是关的", ok ? "info" : "error");
}
const clampOpacity = (v: number) => Math.min(1, Math.max(0.35, Number(v) || 0.96));
/** 数字框里可能被打空或写成 NaN：兜到区间内，别让配置里出现 0 分钟。 */
function num(v: unknown, lo: number, hi: number): number {
  const n = Math.round(Number(v));
  return Number.isFinite(n) ? Math.min(hi, Math.max(lo, n)) : lo;
}

// ---------------------------------------------------------------- 勿扰 / 记录
const status = ref<ReminderStatus | null>(null);
const log = ref<ReminderFired[]>([]);
let timer: number | undefined;

async function refresh() {
  if (!isTauri) return;
  try {
    const [s, l] = await Promise.all([api.reminderStatus(), api.reminderLog()]);
    status.value = s;
    log.value = l;
  } catch {
    /* 后端没起来就算了，别在设置页报错刷 */
  }
}
function addDnd() {
  r.value.Quiet.Dnd.push("23:00-07:00");
}
function dndAt(i: number) {
  return r.value.Quiet.Dnd[i] ?? "";
}
/** `Dnd` 存的是 `"HH:MM-HH:MM"`；这里拆成两个时间框写回去。 */
function dndSet(i: number, part: 0 | 1, v: string) {
  const cur = dndAt(i).split("-");
  const a = (part === 0 ? v : cur[0] ?? "").slice(0, 5);
  const b = (part === 1 ? v : cur[1] ?? "").slice(0, 5);
  r.value.Quiet.Dnd[i] = `${a}-${b}`;
}
function dndDrop(i: number) {
  r.value.Quiet.Dnd.splice(i, 1);
}
function dismissNow() {
  if (!isTauri) return;
  api.reminderHide().catch(() => undefined);
  toast("已收起当前提醒");
}

function hhmm(mins: number): string {
  const m = Math.min(24 * 60 - 1, Math.max(0, Math.round(mins)));
  return `${String(Math.floor(m / 60)).padStart(2, "0")}:${String(m % 60).padStart(2, "0")}`;
}
function fromClock(v: string): number {
  const [h, m] = v.split(":").map((x) => Number(x) || 0);
  return Math.min(24 * 60 - 1, Math.max(0, h * 60 + m));
}
function span(v: number): string {
  const m = Math.max(0, Math.round(v / 60));
  return m < 60 ? `${m} 分钟` : `${Math.floor(m / 60)} 小时 ${m % 60} 分`;
}
function at(iso: string): string {
  return iso.slice(11, 16);
}

watch(open, (v) => {
  if (v) {
    refresh();
    timer = window.setInterval(refresh, 5000);
  } else if (timer) {
    window.clearInterval(timer);
    timer = undefined;
  }
});
onBeforeUnmount(() => {
  if (timer) window.clearInterval(timer);
});
</script>

<template>
  <Dialog v-model:open="open" title="健康提醒" :width="680" description="什么时候提醒你、提醒长什么样、什么时候闭嘴。">
    <div class="top">
      <Segmented
        :model-value="tab"
        :options="[
          { value: 'rules', label: '规则' },
          { value: 'style', label: '样式' },
          { value: 'quiet', label: '勿扰与记录' },
        ]"
        size="sm"
        @change="(v: any) => (tab = v)"
      />
      <span class="grow" />
      <Button size="sm" icon="eye" @click="preview">立即预览</Button>
    </div>

    <!-- 规则 -->
    <div v-if="tab === 'rules'" class="list">
      <div v-for="m in META" :key="m.id" class="item" :class="{ off: !rule(m).IsEnabled }">
        <div class="ihd">
          <Switch size="sm" :model-value="rule(m).IsEnabled" @change="(v: boolean) => (rule(m).IsEnabled = v)" />
          <span class="nm">{{ m.name }}</span>
          <span class="tag">{{ formText(effective(m)) }} · {{ anchorText(effective(m)) }}</span>
        </div>
        <p class="ds">{{ m.desc }}</p>
        <div v-if="rule(m).IsEnabled" class="fields">
          <label v-if="m.clock">
            <span>{{ m.ask }}</span>
            <Input
              class="num"
              type="time"
              size="sm"
              :model-value="hhmm(rule(m).Minutes)"
              @update:model-value="(v: any) => (rule(m).Minutes = fromClock(String(v)))"
            />
          </label>
          <label v-else>
            <span>{{ m.ask }}</span>
            <Input
              class="num"
              type="number"
              size="sm"
              :model-value="rule(m).Minutes"
              @update:model-value="(v: any) => (rule(m).Minutes = num(v, 1, 1440))"
            />
            <em>分钟</em>
          </label>
          <label v-if="m.gap">
            <span>离开多久算打断</span>
            <Input
              class="num"
              type="number"
              size="sm"
              :model-value="rule(m).GapMinutes"
              @update:model-value="(v: any) => (rule(m).GapMinutes = num(v, 1, 120))"
            />
            <em>分钟</em>
          </label>
          <label v-if="m.every && !ONESHOT.has(m.id)">
            <span>最短间隔</span>
            <Input
              class="num"
              type="number"
              size="sm"
              :model-value="rule(m).EveryMinutes"
              @update:model-value="(v: any) => (rule(m).EveryMinutes = num(v, 0, 720))"
            />
            <em>分钟（0=同阈值）</em>
          </label>
        </div>
      </div>
      <p class="tip">
        两条提醒之间至少隔 20 秒，所以同一时刻只会说一句。「连续打字」需要系统键盘钩子：它只数按键的次数和时刻，
        不读按了什么，关掉这条规则钩子就一起摘掉。
      </p>
    </div>

    <!-- 样式 -->
    <div v-else-if="tab === 'style'" class="cols">
      <div class="col">
        <div class="lbl">编辑谁的样式</div>
        <select class="sel" :value="target" @change="pickTarget(($event.target as HTMLSelectElement).value)">
          <option value="global">全局默认</option>
          <option v-for="m in META" :key="m.id" :value="m.id">{{ m.name }}</option>
        </select>
        <div class="row">
          <Button v-if="target !== 'global'" size="sm" variant="outline" :disabled="!hasOwn" @click="followGlobal">
            改为跟随全局
          </Button>
          <Button v-if="target === 'global'" size="sm" variant="outline" @click="resetStyle">恢复默认</Button>
        </div>

        <div class="lbl">形式</div>
        <div class="pills">
          <button
            v-for="f in FORMS"
            :key="f.value"
            class="pill"
            :class="{ on: editing.Form === f.value }"
            @click="editing.Form = f.value"
          >
            {{ f.label }}
          </button>
        </div>
        <p class="mini">
          {{
            isOs
              ? "系统通知由 Windows 决定显示多久和位置；系统不接（通知被关了）时自动退回横幅。"
              : isSheet
                ? "遮罩会盖住整个工作区，硬模式还能抢焦点、必须点确认才消失。"
                : "横幅和卡片都不抢焦点：正在打字的手不会被打断。"
          }}
        </p>

        <div class="lbl">位置</div>
        <select class="sel" v-model="editing.Anchor">
          <option v-for="a in anchorOptions" :key="a" :value="a">{{ ANCHOR_LABELS[a] }}</option>
        </select>
        <div class="grid">
          <label>
            <span>横向边距</span>
            <Input v-model.number="editing.MarginX" class="num" type="number" size="sm" min="0" max="2000" />
            <em>px</em>
          </label>
          <label>
            <span>纵向边距</span>
            <Input v-model.number="editing.MarginY" class="num" type="number" size="sm" min="0" max="2000" />
            <em>px</em>
          </label>
          <label>
            <span>宽</span>
            <Input v-model.number="editing.Width" class="num" type="number" size="sm" min="0" max="2000" />
            <em>0=默认</em>
          </label>
          <label>
            <span>高</span>
            <Input v-model.number="editing.Height" class="num" type="number" size="sm" min="0" max="2000" />
            <em>0=默认</em>
          </label>
        </div>
      </div>

      <div class="col">
        <div class="lbl">停留与外观</div>
        <div class="grid">
          <label>
            <span>自动消失</span>
            <Input v-model.number="editing.Seconds" class="num" type="number" size="sm" min="0" max="600" />
            <em>秒（0=不消失）</em>
          </label>
          <label>
            <span>不透明度</span>
            <input class="rng" type="range" min="0.35" max="1" step="0.01" v-model.number="editing.Opacity" />
            <em>{{ editing.Opacity.toFixed(2) }}</em>
          </label>
        </div>
        <div class="stack">
          <label class="sw"><span>置顶显示</span><Switch size="sm" v-model="editing.AlwaysOnTop" /></label>
          <label class="sw"><span>显示剩余时间进度条</span><Switch size="sm" v-model="editing.ShowProgress" /></label>
          <label class="sw" :class="{ dis: !isSheet }">
            <span>硬模式（抢焦点，必须点确认）</span>
            <Switch size="sm" :disabled="!isSheet" v-model="editing.Hard" />
          </label>
          <label class="sw"><span>出声</span><Switch size="sm" v-model="editing.Bell" /></label>
        </div>
        <template v-if="editing.Bell">
          <div class="lbl">声音</div>
          <select class="sel" v-model="editing.Sound">
            <option v-for="o in SOUNDS" :key="o.value" :value="o.value">{{ o.label }}</option>
          </select>
          <label v-if="editing.Sound === 'custom'" class="file">
            <span>音频文件路径（wav / mp3）</span>
            <Input v-model="editing.SoundFile" size="sm" placeholder="C:\\Users\\me\\Music\\ping.wav" />
          </label>
        </template>
        <p class="mini">
          尺寸和边距都按普通屏幕像素理解（高分屏自动换算）。认不出的取值后端会退回默认，不会把提醒画到屏幕外。
        </p>
      </div>
    </div>

    <!-- 勿扰与记录 -->
    <div v-else class="cols">
      <div class="col">
        <div class="lbl">这些时候别说</div>
        <div class="stack">
          <label class="sw"><span>我离开电脑时</span><Switch size="sm" v-model="r.Quiet.WhenAway" /></label>
          <label class="sw"><span>屏幕锁着时</span><Switch size="sm" v-model="r.Quiet.WhenLocked" /></label>
          <label class="sw"><span>暂停记录时</span><Switch size="sm" v-model="r.Quiet.WhenPaused" /></label>
        </div>
        <p class="mini">
          关掉开关=这段时间照样计时（只是不说），你回到电脑前会立刻收到那条已经超时的提醒；开着=这段时间重新计时。
        </p>

        <div class="lbl">勿扰时段</div>
        <div v-for="(_, i) in r.Quiet.Dnd" :key="i" class="dnd">
          <Input
            type="time"
            size="sm"
            class="tm"
            :model-value="dndAt(i).split('-')[0] ?? ''"
            @update:model-value="(v: any) => dndSet(i, 0, String(v))"
          />
          <span class="dash">—</span>
          <Input
            type="time"
            size="sm"
            class="tm"
            :model-value="dndAt(i).split('-')[1] ?? ''"
            @update:model-value="(v: any) => dndSet(i, 1, String(v))"
          />
          <IconButton icon="x" size="sm" title="删除这段时间" @click="dndDrop(i)" />
        </div>
        <div class="row">
          <Button size="sm" variant="outline" icon="plus" @click="addDnd">添加时段</Button>
          <span class="mini">结束早于开始就算跨夜（22:00-06:00 没问题）</span>
        </div>
      </div>

      <div class="col">
        <div class="lbl">今天已经说过</div>
        <div v-if="!log.length" class="mini empty">还没有提醒过。点上面「立即预览」试一条。</div>
        <ul v-else class="log">
          <li v-for="(f, i) in log" :key="i">
            <b>{{ at(f.at) }}</b>
            <span class="lg-t">{{ f.title }}</span>
            <p>{{ f.body }}</p>
          </li>
        </ul>
        <div class="row">
          <Button size="sm" variant="outline" :disabled="!status?.firedToday" @click="dismissNow">收起当前提醒</Button>
        </div>
      </div>
    </div>

    <template #footer>
      <span class="st">
        {{
          status
            ? `连续坐了 ${span(status.activeSecs)} · 今天 ${status.firedToday} 次 · 键盘钩子${status.keys ? "在跑" : "未装"}${status.dnd ? " · 勿扰中" : ""}`
            : "打开桌面版后才能看到实时状态"
        }}
      </span>
      <Button size="sm" @click="open = false">完成</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.top {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 12px;
}
.grow {
  flex: 1;
}
.list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.item {
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  padding: 9px 11px;
}
.item.off {
  opacity: 0.62;
}
.ihd {
  display: flex;
  align-items: center;
  gap: 8px;
}
.nm {
  font-size: var(--fs-sm);
  font-weight: 600;
}
.tag {
  margin-left: auto;
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
}
.ds {
  margin: 3px 0 0;
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
}
.fields {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 14px;
  margin-top: 8px;
}
.fields label,
.grid label,
.file {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: var(--fs-xs);
  color: var(--foreground);
}
.fields em,
.grid em {
  font-style: normal;
  color: var(--muted-foreground);
  white-space: nowrap;
}
.num {
  width: 62px;
  flex: none;
}
.num :deep(input) {
  text-align: right;
}
.cols {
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
.lbl {
  font-size: var(--fs-xs);
  font-weight: 600;
  color: var(--muted-foreground);
  margin-top: 2px;
}
.grid {
  display: grid;
  grid-template-columns: 1fr;
  gap: 6px;
}
.stack {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.sw {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: var(--fs-xs);
}
.sw > span {
  flex: 1;
  min-width: 0;
}
.sw.dis {
  opacity: 0.55;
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
.sel {
  height: 26px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--card);
  color: var(--foreground);
  font-size: var(--fs-xs);
  padding: 0 6px;
  width: 100%;
}
.rng {
  width: 120px;
}
.file {
  flex-direction: column;
  align-items: stretch;
  gap: 4px;
}
.row {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-wrap: wrap;
}
.dnd {
  display: flex;
  align-items: center;
  gap: 6px;
}
.tm {
  width: 96px;
  flex: none;
}
.dash {
  color: var(--muted-foreground);
}
.mini {
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
}
.tip {
  margin: 2px 0 0;
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
}
.log {
  list-style: none;
  margin: 0;
  padding: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-height: 260px;
  overflow-y: auto;
}
.log li {
  border-left: 2px solid var(--border);
  padding-left: 8px;
}
.log b {
  font-size: var(--fs-xs);
  font-variant-numeric: tabular-nums;
  color: var(--muted-foreground);
  margin-right: 6px;
}
.lg-t {
  font-size: var(--fs-sm);
  font-weight: 600;
}
.log p {
  margin: 2px 0 0;
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
}
.empty {
  border: 1px dashed var(--border);
  border-radius: var(--radius-md);
  padding: 10px;
  text-align: center;
}
.st {
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
}
</style>
