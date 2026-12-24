<script setup lang="ts">
// 摄像头在座检测的标定窗口。
//
// 布局按「先拍一张 → 画框 → 记参考值 → 调节奏」的顺序分三组，左边是画面与动作，右边是设置。
// 2.0.5 起的两件事决定了这里的写法：
//   1) 摄像头按拍照的方式用——点一次开设备约 1~2 秒、取一张就释放，所以底图必须现拍，不显示旧文件；
//   2) 照片不落盘——后端把 PNG 字节随命令返回，前端转成 object URL 显示，关掉窗口即回收。
//
// 标定流程：人坐在镜头前点「抓拍一帧」→ 把框拖到上半身大致范围 → 再拍一次并「记下参考值」→
// 「立即检测」验证（应显示有人）。走开几十秒再点，应显示无人。
import { computed, ref, watch } from "vue";
import { api, isTauri, type Presence, type PresenceCam, type PresenceSnapshot } from "../../lib/api";
import { toast } from "../../lib/store";
import { Button, Dialog, IconButton, Input, Switch } from "../ui";
import Icon from "../Icon.vue";

const props = defineProps<{ presence: Presence }>();
const open = defineModel<boolean>("open", { required: true });

const p = computed(() => props.presence);
const img = ref<HTMLImageElement | null>(null);
/**
 * 底图的 `data:` URL。
 *
 * 用 data: 而不是 `URL.createObjectURL()`：外壳的 CSP 是
 * `img-src 'self' data: taiicon: http://taiicon.localhost`，没有 `blob:`，
 * 于是 object URL 画出来的 <img> 会被直接挡掉 —— 表现就是「拍完了却看不见预览」。
 * 图片本来就是后端从内存里给过来的字节，编成 data URL 既不动 CSP 也不落盘。
 */
const shotUrl = ref("");
/** 画面上这张是不是这一次新拍的（false = 沿用上一次留在内存里的那张）。 */
const shotIsNew = ref(true);
const busy = ref(false);
const checking = ref(false);
const snap = ref<PresenceSnapshot | null>(null);
const err = ref("");
/** 占比参考值（抓拍后由「记下参考值」写入）。 */
const lastScore = ref<number | null>(null);

const GHOST = "先点下面的「抓拍一帧」：摄像头只在这一刻被打开约 1~2 秒。";

/** 字节 → base64。分块转，直接 `String.fromCharCode(...arr)` 在几十万字节时会把调用栈撑爆。 */
function dataUrl(bytes: number[]): string {
  const arr = Uint8Array.from(bytes);
  let bin = "";
  for (let i = 0; i < arr.length; i += 0x8000) {
    bin += String.fromCharCode(...arr.subarray(i, i + 0x8000));
  }
  return `data:image/png;base64,${btoa(bin)}`;
}

function showShot(png: number[], fresh = true) {
  if (!png?.length) return false;
  shotUrl.value = dataUrl(png);
  shotIsNew.value = fresh;
  return true;
}

async function grab() {
  if (!isTauri) return toast("请在桌面版里使用", "error");
  busy.value = true;
  err.value = "";
  try {
    const s = await api.presenceSnapshot();
    snap.value = s;
    lastScore.value = s.score;
    showShot(s.png, true);
    // 等图真正解码完再报「已抓拍」：不然提示出来了、画面还空着，看着像没拍成。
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
    // 只更新判定结果，底图与宽高留着（没有底图时不显示画面，也不必为它再开一次设备）：
    // 把 png 清成空数组会让画面上那张图「凭空消失」，而区域框还按老尺寸画着。
    snap.value = { png: snap.value?.png ?? [], width: snap.value?.width ?? 0, height: snap.value?.height ?? 0, score: s.score, state: s };
    lastScore.value = s.score;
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

// ---------------------------------------------------------------- 选哪一台、用什么格式
//
// 一台摄像头「打不开」绝大多数不是权限问题，而是我们要求的像素格式它不给（错误码 0xC00D36B4）。
// 所以这里把设备列表和它支持的格式摊开给用户挑：换一台，或点名一种格式，比猜原因有用得多。
const cams = ref<PresenceCam[]>([]);
const camsBusy = ref(false);

/** `formats = false` 只列名字（纯枚举，不开设备）；`true` 会临时打开每台读格式，指示灯可能闪一下。 */
async function loadCams(formats = false) {
  if (!isTauri) return;
  camsBusy.value = true;
  try {
    cams.value = await api.presenceDevices(formats);
    if (!cams.value.length) toast("系统里没有可用的摄像头", "error");
  } catch (e) {
    err.value = typeof e === "string" ? e : String(e);
  } finally {
    camsBusy.value = false;
  }
}

/** 当前那台：先认 link（拔掉别的摄像头时序号会变），再退回序号。 */
const cam = computed(
  () => cams.value.find((c) => p.value.Device && c.link === p.value.Device) ?? cams.value.find((c) => c.index === p.value.DeviceIndex) ?? cams.value[0] ?? null,
);

function pickCam(i: number) {
  const c = cams.value[i];
  if (!c) return;
  p.value.Device = c.link;
  p.value.DeviceIndex = c.index;
  // 换机器后原来的格式未必还支持，回到自动
  if (p.value.Format && !fourccsOf(c).includes(p.value.Format)) p.value.Format = "";
}

/** 这台报过的四字码，出现次数多的排前面。 */
function fourccsOf(c: PresenceCam | null): string[] {
  const m = new Map<string, number>();
  for (const f of c?.formats ?? []) m.set(f.fourcc, (m.get(f.fourcc) ?? 0) + 1);
  return [...m.entries()].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0])).map(([k]) => k);
}
const fourccs = computed(() => fourccsOf(cam.value));
const fmtSizes = computed(() => (cam.value?.formats ?? []).slice(0, 8).map((f) => `${f.width}×${f.height} ${f.fourcc}`));
const MAXW = [0, 640, 960, 1280, 1920];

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
  if (!shotUrl.value) return;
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
const roiText = computed(() => {
  const r = p.value.Roi;
  return `左 ${(r.X * 100).toFixed(0)}% · 上 ${(r.Y * 100).toFixed(0)}% · 宽 ${(r.W * 100).toFixed(0)}% · 高 ${(r.H * 100).toFixed(0)}%`;
});

// ---------------------------------------------------------------- 状态读法
const st = computed(() => snap.value?.state ?? null);
const stateText = computed(() => {
  const s = st.value;
  if (!s) return "还没拍过";
  if (s.error) return s.error;
  const g = s.guess === "present" ? "有人" : s.guess === "absent" ? "无人" : s.guess === "dark" ? "画面太暗" : s.guess === "roi" ? "区域太小" : "未测";
  return `最近一帧：${g} · 占比 ${(s.score * 100).toFixed(0)}% · 亮度 ${s.luma.toFixed(0)} · 动静 ${s.motion.toFixed(0)}`;
});
const ok = computed(() => !!st.value && !st.value.error && st.value.guess !== "");
/** 距今多久没结果（拍一张就走，所以这里能看出它确实松开了设备）。 */
const ageText = computed(() => {
  const a = st.value?.ageSecs;
  if (a === null || a === undefined) return "从未";
  if (a < 60) return `${a} 秒前`;
  if (a < 3600) return `${(a / 60).toFixed(0)} 分钟前`;
  return `${(a / 3600).toFixed(1)} 小时前`;
});

watch(open, (v) => {
  if (!v) {
    // 关掉窗口就把画面从界面里丢掉（后端内存里那张还会留着，下次打开直接复用）。
    shotUrl.value = "";
    snap.value = null;
    lastScore.value = null;
    err.value = "";
    return;
  }
  if (!cams.value.length) void loadCams(false);
  // 上一次拍的那张还在内存里就先画出来，免得重开一次窗口要再等一次摄像头。
  void api
    .presenceShot()
    .then((sh) => {
      if (!sh.png.length || !showShot(sh.png, false)) return;
      err.value = "";
      const prev = snap.value;
      // 数值只在已经测过的时候跟着走（没有 Measurement 就留着「还没拍过」，不编一个假的出来）。
      if (prev) snap.value = { ...prev, png: sh.png, width: sh.width, height: sh.height };
    })
    .catch(() => undefined);
});
</script>

<template>
  <Dialog v-model:open="open" title="标定在座检测区域" :width="880" description="人坐在镜头前抓拍一帧，把框拖到上半身大致占住的位置，再记下参考值。">
    <div class="wrap">
      <p class="lede">
        <Icon name="shield" :size="13" />
        需要判断时才开摄像头：对焦约 1 秒、拍一张、随即释放设备（指示灯不长亮，微信 / Teams 随时能用）。
        画面只在内存里算，<b>磁盘上没有照片</b>，也不联网。
      </p>

      <div class="cols">
        <!-- 取景：底图 + 动作 + 结果 -->
        <section class="col view">
          <div class="stage" @pointerdown="down" @pointermove="move" @pointerup="up" @pointercancel="up">
            <img v-if="shotUrl" ref="img" :src="shotUrl" alt="摄像头抓拍" draggable="false" />
            <div v-else class="ph">
              <Icon name="video" :size="22" />
              <span>{{ GHOST }}</span>
            </div>
            <div v-if="shotUrl" class="roi" :class="{ live: !!dragFrom }" :style="roiStyle">
              <span class="roi-l">{{ (p.Roi.W * 100).toFixed(0) }} × {{ (p.Roi.H * 100).toFixed(0) }}%</span>
              <i class="h nw" /><i class="h ne" /><i class="h sw" /><i class="h se" />
            </div>
            <div v-if="shotUrl" class="hint">{{ shotIsNew ? "按住拖动即可重画区域" : "这是上一次抓拍留下的画面，点「抓拍一帧」取新的" }}</div>
          </div>

          <div class="row">
            <Button size="sm" variant="primary" icon="camera" :loading="busy" @click="grab">抓拍一帧</Button>
            <Button size="sm" icon="ring" :loading="checking" @click="check">立即检测</Button>
            <span class="grow" />
            <IconButton icon="restore" title="恢复默认区域" size="sm" @click="resetRoi" />
          </div>
          <div class="note" :class="{ bad: !!err, good: ok && !err }">{{ err || stateText }}</div>
          <dl class="readout">
            <div><dt>判定区域</dt><dd>{{ roiText }}</dd></div>
            <div><dt>设备</dt><dd>{{ st?.device || "未识别" }}</dd></div>
            <div><dt>取帧方式</dt><dd>{{ st?.mode || "还没成功打开过" }}</dd></div>
            <div><dt>已抓拍</dt><dd>{{ st?.frames ?? 0 }} 帧 · {{ ageText }}</dd></div>
            <div><dt>摄像头</dt><dd>{{ st?.cameraOn ? "此刻开着" : "已释放" }}</dd></div>
            <div><dt>离座计数</dt><dd>{{ st?.negatives ?? 0 }} / {{ p.Confirm }}</dd></div>
          </dl>
        </section>

        <!-- 设置：三组 -->
        <div class="col sets">
          <div class="grp">
            <h4><Icon name="video" :size="13" /> 取景设备</h4>
            <div class="row">
              <select class="sel wide" :value="cams.findIndex((c) => c === cam)" @change="pickCam(Number(($event.target as HTMLSelectElement).value))">
                <option v-for="(c, i) in cams" :key="c.link || i" :value="i">{{ c.name || `摄像头 ${c.index + 1}` }}（第 {{ c.index + 1 }} 个）</option>
                <option v-if="!cams.length" :value="-1">没找到摄像头</option>
              </select>
              <Button size="sm" variant="ghost" :disabled="camsBusy" @click="loadCams(false)">{{ camsBusy ? "扫描中…" : "重新扫描" }}</Button>
            </div>
            <div class="row">
              <span class="lbl">像素格式</span>
              <button class="pill" :class="{ on: !p.Format }" @click="p.Format = ''">自动</button>
              <button v-for="f in fourccs" :key="f" class="pill" :class="{ on: p.Format === f }" @click="p.Format = f">{{ f }}</button>
              <Button size="sm" variant="ghost" :disabled="camsBusy" @click="loadCams(true)">读取支持格式</Button>
            </div>
            <div class="row">
              <span class="lbl">宽度上限</span>
              <select class="sel" :value="p.MaxW" @change="p.MaxW = Number(($event.target as HTMLSelectElement).value)">
                <option v-for="w in MAXW" :key="w" :value="w">{{ w === 0 ? "不限" : w }}</option>
              </select>
              <span class="muted">在座检测只要看清有没有人，小图更省电也更快</span>
            </div>
            <p v-if="fmtSizes.length" class="tip">这台支持：{{ fmtSizes.join("，") }}{{ (cam?.formats.length ?? 0) > 8 ? "…" : "" }}</p>
            <p v-else class="tip">点「读取支持格式」会临时开一下设备（指示灯闪一下）列出手动的选项；不点也能用，程序会自己试。</p>
            <p v-if="p.Format && fourccs.length && !fourccs.includes(p.Format)" class="tip bad">
              这台设备没报过 {{ p.Format }}，实际会退回自动挑选（左侧「取帧方式」会写最终用了哪种）。
            </p>
          </div>

          <div class="grp">
            <h4><Icon name="ring" :size="13" /> 判定与参考值</h4>
            <div class="row">
              <Button size="sm" variant="outline" :disabled="lastScore === null" @click="useReference">
                记下参考值{{ lastScore !== null ? ` ${(lastScore * 100).toFixed(0)}%` : "" }}
              </Button>
              <select v-model.number="p.Sensitivity" class="sel">
                <option :value="0.5">保守（更难判离座）</option>
                <option :value="0.65">标准</option>
                <option :value="0.8">激进（更快判离座）</option>
              </select>
            </div>
            <p class="tip">
              参考值 = 你坐在原位时框内的肤色占比（当前 {{ (p.Reference * 100).toFixed(0) }}%）。
              占比掉到它的 {{ (p.Sensitivity * 100).toFixed(0) }}% 以下（即 {{ (p.Reference * p.Sensitivity * 100).toFixed(0) }}%）就开始往「无人」计数。
            </p>
            <p class="tip">框只该框住你坐着时会占住的那部分画面：把椅子、猫窝、门都框进去会误判成「一直有人」。</p>
          </div>

          <div class="grp">
            <h4><Icon name="clock" :size="13" /> 什么时候拍一张</h4>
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
            </div>
            <p class="tip">
              每次复查就是「开设备 → 对焦 → 拍一张 → 关设备」，约 1~2 秒；其余时间摄像头是释放的。
              连着 3 次拍不成（被占用、驱动不给格式）就放弃这一轮，退回原来的「5 分钟无键鼠输入才算离开」，不会误停统计。
            </p>
          </div>

          <div class="grp">
            <h4><Icon name="sliders" :size="13" /> 调试</h4>
            <label class="row">
              <Switch v-model="p.DebugFrame" size="sm" />
              <span>留最新一张完整画面（只在本机）</span>
            </label>
            <p class="tip">
              开着它，每次抓到的<b>整帧原尺寸</b>画面会覆盖写到 <code>Data\Presence\last-frame.png</code>，
              判错了可以直接看图对现场。这是排查用的例外：默认关，关掉本项或关掉整个功能都会把这张删掉，
              平时依旧是一张图片都不落地。
            </p>
          </div>
        </div>
      </div>
    </div>

    <template #footer>
      <span class="muted">{{ st?.mode ? `${st.mode} · ` : "" }}摄像头 {{ st?.cameraOn ? "此刻开着" : "已释放" }}</span>
      <Button size="sm" @click="open = false">完成</Button>
    </template>
  </Dialog>
</template>

<style scoped>
.wrap {
  display: flex;
  flex-direction: column;
  gap: 10px;
}
.lede {
  display: flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  padding: 6px 8px;
  border-radius: var(--radius-sm);
  background: var(--muted);
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
}
.cols {
  display: grid;
  grid-template-columns: 372px 1fr;
  gap: 16px;
  align-items: start;
}
.col {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-width: 0;
}
.sets {
  gap: 14px;
}
.grp {
  display: flex;
  flex-direction: column;
  gap: 7px;
}
.grp h4 {
  display: flex;
  align-items: center;
  gap: 5px;
  margin: 0 0 1px;
  padding-bottom: 5px;
  border-bottom: 1px solid var(--border);
  font-size: var(--fs-xs);
  font-weight: 600;
  color: var(--foreground);
}
.row {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}
.grow {
  flex: 1;
}
.lbl {
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  white-space: nowrap;
}
.muted {
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
}
.tip {
  margin: 0;
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
}
.tip.bad {
  color: var(--destructive);
}
.readout {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 2px 10px;
  margin: 0;
  padding-top: 6px;
  border-top: 1px solid var(--border);
}
.readout > div {
  display: flex;
  gap: 5px;
  min-width: 0;
}
.readout dt {
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  white-space: nowrap;
}
.readout dd {
  margin: 0;
  font-size: var(--fs-xs);
  color: var(--foreground);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.note {
  font-size: var(--fs-xs);
  line-height: 16px;
  color: var(--muted-foreground);
  min-height: 32px;
  padding: 6px 8px;
  border-radius: var(--radius-sm);
  background: var(--muted);
  word-break: break-word;
}
.note.bad {
  color: var(--destructive);
}
.note.good {
  color: var(--primary-text);
}
.stage {
  position: relative;
  width: 100%;
  aspect-ratio: 4 / 3;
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
  border: 1.5px dashed var(--primary);
  background: color-mix(in srgb, var(--primary) 12%, transparent);
  border-radius: 2px;
}
.roi.live {
  border-style: solid;
}
.roi-l {
  position: absolute;
  top: -16px;
  left: 0;
  font-size: 10px;
  color: var(--primary-text);
}
.h {
  position: absolute;
  width: 7px;
  height: 7px;
  background: var(--primary);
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
  padding: 2px 6px;
  border-radius: 999px;
  background: rgba(0, 0, 0, 0.45);
  color: #fff;
  font-size: 10px;
}
.grid {
  display: grid;
  grid-template-columns: repeat(3, 1fr);
  gap: 8px;
}
.grid label {
  display: flex;
  align-items: center;
  gap: 4px;
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
}
.grid label span {
  flex: 1;
  line-height: 14px;
}
.grid label em {
  font-style: normal;
  color: var(--muted-foreground);
}
.num {
  width: 52px;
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
.sel.wide {
  flex: 1;
  max-width: none;
  min-width: 0;
}
.pill {
  font: inherit;
  font-size: var(--fs-xs);
  color: var(--muted-foreground);
  background: var(--muted);
  border: 1px solid var(--border);
  border-radius: 999px;
  padding: 2px 9px;
  cursor: pointer;
}
.pill.on {
  color: var(--primary-text);
  background: var(--primary);
  border-color: transparent;
}
</style>
