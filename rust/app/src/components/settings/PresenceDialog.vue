<script setup lang="ts">
// 摄像头在座检测的标定窗口（2.0.1）。
//
// 一张抓拍底图 + 可拖拽的标定区域。判定只看框里的内容，所以框画得准不准直接决定效果：
//   1) 人坐在镜头前点「抓拍一帧」；2) 把框拖到上半身/脸部大致范围；3) 再点一次「抓拍」并把看到的占比记为参考值；
//   4) 「立即检测」验证一次（应显示"有人"）。走开几十秒后再点，应显示"无人"。
// 画面只在内存里参与计算，唯一落盘的是这张标定底图（Data/Presence/calibrate.png），可随时删除。
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { api, isTauri, presenceImageUrl, type Presence, type PresenceSnapshot } from "../../lib/api";
import { toast } from "../../lib/store";
import { Button, Dialog, IconButton, Input } from "../ui";
import Icon from "../Icon.vue";

const props = defineProps<{ presence: Presence }>();
const open = defineModel<boolean>("open", { required: true });

const p = computed(() => props.presence);
const img = ref<HTMLImageElement | null>(null);
const src = ref("");
const busy = ref(false);
const checking = ref(false);
const snap = ref<PresenceSnapshot | null>(null);
const err = ref("");
/** 占比参考值（抓拍后由「记下参考值」写入）。 */
const lastScore = ref<number | null>(null);

const GHOST = "拖出的框就是判定区域：只框住你坐着时会占住的那部分画面。";

function url() {
  return isTauri ? presenceImageUrl() : "";
}

async function grab() {
  if (!isTauri) return toast("请在桌面版里使用", "error");
  busy.value = true;
  err.value = "";
  try {
    const s = await api.presenceSnapshot();
    snap.value = s;
    lastScore.value = s.score;
    src.value = `${url()}#${Date.now()}`;
    await img.value?.decode().catch(() => {});
    toast(s.score > 0 ? `已抓拍，区域占比 ${(s.score * 100).toFixed(0)}%` : "已抓拍");
  } catch (e) {
    err.value = typeof e === "string" ? e : String(e);
  } finally {
    busy.value = false;
  }
}

async function check() {
  if (!isTauri) return;
  checking.value = true;
  err.value = "";
  try {
    const s = await api.presenceCheck();
    snap.value = { file: "", width: 0, height: 0, score: s.score, state: s };
    lastScore.value = s.score;
    src.value = `${url()}#${Date.now()}`;
    toast(s.guess === "absent" ? "这一帧判为无人" : s.guess === "present" ? "这一帧判为有人" : "判不出来，请看下方原因");
  } catch (e) {
    err.value = typeof e === "string" ? e : String(e);
  } finally {
    checking.value = false;
  }
}

function useReference() {
  if (lastScore.value === null) return toast("先点「抓拍一帧」", "error");
  if (lastScore.value <= 0.02) return toast("当前占比太低，请先坐在镜头前再抓拍", "error");
  p.value.Reference = Math.round(lastScore.value * 1000) / 1000;
  toast(`参考值已设为 ${(p.value.Reference * 100).toFixed(0)}%`);
}

function resetRoi() {
  p.value.Roi = { X: 0.25, Y: 0.1, W: 0.5, H: 0.7 };
}

// ---------------------------------------------------------------- 拖拽画框
interface Pt {
  x: number;
  y: number;
}
const dragging = ref<Pt | null>(null);
const dragFrom = ref<Pt | null>(null);

function box(el: HTMLElement) {
  const r = el.getBoundingClientRect();
  return { left: r.left, top: r.top, width: r.width, height: r.height };
}
function point(e: PointerEvent, el: HTMLElement): Pt {
  const b = box(el);
  return { x: clamp((e.clientX - b.left) / b.width), y: clamp((e.clientY - b.top) / b.height) };
}
const clamp = (v: number) => Math.min(1, Math.max(0, v));

function down(e: PointerEvent) {
  const host = e.currentTarget as HTMLElement;
  if (!src.value) return;
  host.setPointerCapture(e.pointerId);
  dragFrom.value = point(e, host);
  dragging.value = dragFrom.value;
}
function move(e: PointerEvent) {
  if (!dragFrom.value) return;
  const host = e.currentTarget as HTMLElement;
  dragging.value = point(e, host);
  const [a, b] = [dragFrom.value, dragging.value];
  p.value.Roi = {
    X: Math.min(a.x, b.x),
    Y: Math.min(a.y, b.y),
    W: Math.abs(a.x - b.x),
    H: Math.abs(a.y - b.y),
  };
}
function up() {
  if (!dragFrom.value) return;
  dragFrom.value = null;
  dragging.value = null;
  if (p.value.Roi.W < 0.05 || p.value.Roi.H < 0.05) toast("框太小了，判定会不稳", "error");
}

const roiStyle = computed(() => ({
  left: `${p.value.Roi.X * 100}%`,
  top: `${p.value.Roi.Y * 100}%`,
  width: `${p.value.Roi.W * 100}%`,
  height: `${p.value.Roi.H * 100}%`,
}));

const st = computed(() => snap.value?.state ?? null);
const stateText = computed(() => {
  const s = st.value;
  if (!s) return "还没检测";
  if (s.error) return s.error;
  const g = s.guess === "present" ? "有人" : s.guess === "absent" ? "无人" : s.guess === "dark" ? "画面太暗" : s.guess === "roi" ? "区域太小" : "未测";
  return `最近一帧：${g} · 占比 ${(s.score * 100).toFixed(0)}% · 亮度 ${s.luma.toFixed(0)} · 动静 ${s.motion.toFixed(0)}`;
});
const ok = computed(() => !!st.value && !st.value.error && st.value.guess !== "");

watch(open, (v) => {
  if (!v) {
    src.value = "";
    snap.value = null;
    lastScore.value = null;
    err.value = "";
  } else {
    // 之前抓拍过就先显示出来，省一次开摄像头
    src.value = url();
  }
});

onBeforeUnmount(() => {
  src.value = "";
});
</script>

<template>
  <Dialog v-model:open="open" title="标定在座检测区域" :width="620" description="人坐在镜头前抓拍一帧，把框拖到你上半身大致占住的位置，再记下参考值。">
    <div class="body">
      <div class="stage" @pointerdown="down" @pointermove="move" @pointerup="up" @pointercancel="up">
        <img v-if="src" ref="img" :src="src" alt="摄像头抓拍" draggable="false" />
        <div v-else class="ph">
          <Icon name="video" :size="22" />
          <span>{{ GHOST }}</span>
        </div>
        <div v-if="src" class="roi" :class="{ live: !!dragFrom }" :style="roiStyle">
          <span class="roi-l">{{ (p.Roi.W * 100).toFixed(0) }} × {{ (p.Roi.H * 100).toFixed(0) }}%</span>
          <i class="h nw" /><i class="h ne" /><i class="h sw" /><i class="h se" />
        </div>
        <div v-if="src" class="hint">在画面上按住拖动即可重画区域</div>
      </div>

      <div class="side">
        <div class="row">
          <Button size="sm" variant="primary" icon="camera" :loading="busy" @click="grab">抓拍一帧</Button>
          <Button size="sm" icon="target" :loading="checking" @click="check">立即检测</Button>
          <IconButton icon="restore" title="恢复默认区域" size="sm" @click="resetRoi" />
        </div>
        <div class="note" :class="{ bad: !!err, good: ok && !err }">{{ err || stateText }}</div>
        <div class="row">
          <Button size="sm" variant="outline" :disabled="lastScore === null" @click="useReference">
            记下参考值{{ lastScore !== null ? ` ${(lastScore * 100).toFixed(0)}%` : "" }}
          </Button>
          <span class="muted">参考值 = 你坐在原位时的占比；占比掉到它的
            {{ (p.Sensitivity * 100).toFixed(0) }}% 以下就开始算无人：{{ (p.Reference * 100).toFixed(0) }}%</span>
        </div>
        <div class="grid">
          <label>
            <span>空闲多久后开始看</span>
            <Input v-model.number="p.IdleSecs" type="number" size="sm" class="num" />
            <em>秒</em>
          </label>
          <label>
            <span>持续空闲时复查</span>
            <Input v-model.number="p.RecheckSecs" type="number" size="sm" class="num" />
            <em>秒</em>
          </label>
          <label>
            <span>连续几次无人</span>
            <Input v-model.number="p.Confirm" type="number" size="sm" class="num" />
            <em>次</em>
          </label>
          <label>
            <span>灵敏度</span>
            <select v-model.number="p.Sensitivity" class="sel">
              <option :value="0.5">保守（更难判离座）</option>
              <option :value="0.65">标准</option>
              <option :value="0.8">激进（更快判离座）</option>
            </select>
          </label>
        </div>
        <p class="tip">
          判定只看单帧、连续几次一致才算数，不保存画面、不联网。判不出来（没摄像头、被占用、太暗）时自动退回原来的「5 分钟无键鼠输入才算离开」，
          不会误停统计。
        </p>
      </div>
    </div>

    <template #footer>
      <span class="muted">摄像头：{{ st?.cameraOn ? "开着" : "关着" }} · 已抓 {{ st?.frames ?? 0 }} 帧 · 设备 {{ st?.device || "未识别" }}</span>
      <Button size="sm" @click="open = false">完成</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.body {
  display: flex;
  gap: 12px;
  align-items: flex-start;
}
.stage {
  position: relative;
  flex: none;
  width: 320px;
  height: 240px;
  border: 1px solid var(--border);
  border-radius: var(--radius-md);
  background: var(--muted);
  overflow: hidden;
  touch-action: none;
  cursor: crosshair;
  user-select: none;
}
.stage img {
  width: 100%;
  height: 100%;
  object-fit: fill;
  display: block;
  pointer-events: none;
  opacity: 0.95;
}
.ph {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
  align-items: center;
  justify-content: center;
  padding: 18px;
  text-align: center;
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  line-height: 16px;
}
.roi {
  position: absolute;
  border: 2px solid var(--primary);
  border-radius: 3px;
  box-shadow: 0 0 0 9999px rgba(9, 9, 11, 0.42);
  transition: border-color var(--dur-1);
}
.roi.live {
  border-style: dashed;
}
.roi-l {
  position: absolute;
  left: 0;
  top: -17px;
  font-size: 10px;
  color: var(--primary-text);
  background: var(--card);
  border-radius: 3px;
  padding: 0 3px;
  white-space: nowrap;
}
.h {
  position: absolute;
  width: 6px;
  height: 6px;
  background: var(--card);
  border: 1px solid var(--primary);
  border-radius: 1px;
}
.h.nw {
  left: -4px;
  top: -4px;
}
.h.ne {
  right: -4px;
  top: -4px;
}
.h.sw {
  left: -4px;
  bottom: -4px;
}
.h.se {
  right: -4px;
  bottom: -4px;
}
.hint {
  position: absolute;
  left: 6px;
  bottom: 6px;
  font-size: 10px;
  padding: 2px 5px;
  border-radius: 4px;
  background: rgba(9, 9, 11, 0.55);
  color: #fff;
  pointer-events: none;
}
.side {
  flex: 1;
  min-width: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
}
.row {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.note {
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
  min-height: 32px;
}
.note.good {
  color: var(--success);
}
.note.bad {
  color: var(--destructive);
}
.muted {
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  line-height: 15px;
}
.grid {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6px 10px;
}
.grid label {
  display: flex;
  align-items: center;
  gap: 5px;
  font-size: var(--fs-xs);
  color: var(--foreground);
}
.grid label > span {
  flex: 1;
  min-width: 0;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}
.grid em {
  font-style: normal;
  color: var(--muted-foreground);
}
.num {
  width: 62px;
  flex: none;
}
.num :deep(input) {
  text-align: right;
}
.sel {
  height: 24px;
  border: 1px solid var(--border);
  border-radius: 6px;
  background: var(--card);
  color: var(--foreground);
  font-size: var(--fs-xs);
  padding: 0 4px;
  max-width: 150px;
}
.tip {
  margin: 0;
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
}
</style>
