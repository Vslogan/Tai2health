//  ws心跳间隔
const TEN_SECONDS_MS = 10 * 1000;
//  检查当前网页的间隔
const CHECK_MS = 1000;
//  一直停在同一个网页时，每隔这么久记一次（关掉浏览器最多丢这么多）
const RECORD_MS = 60 * 1000;
//  重连失败次数进入睡眠状态
const RECONNECTFAIL_SLEEP = 5;
//  没送出去的记录最多留多少条
const FAIL_MAX = 500;
//  Tai WS服务器URL
const WSURL = 'ws://127.0.0.1:8908/TaiWebSentry';

let webSocket = null;
let isConnected = false;
let autoReConnectIntervalId = null;
//  是否处于睡眠状态（来源Tai通知）
let isSleep = false;
//  正在计时的网页 { url, title, icon, startTime }；null：浏览器不在前台，或不计时
let activePage = null;
//  重连失败次数
let reconnectFail = 0;
//  没送出去的记录，连上后补发
let notifyFailList = [];
//  最近一次检查的编号
let lastCheck = 0;

init();

/**
 * 初始化插件（入口
 */
function init() {
    connect();
    checkPage();
    setInterval(checkPage, CHECK_MS);
}

/**
 * 连接Tai
 */
function connect() {
    webSocket = new WebSocket(WSURL);
    webSocket.onopen = (event) => {
        isConnected = true;
        isSleep = false;
        reconnectFail = 0;
        clearInterval(autoReConnectIntervalId);
        chrome.browserAction.setIcon({ path: 'icons/socket-active.png' });
        keepAlive();
        console.log("Connected to Tai");
        const list = notifyFailList;
        notifyFailList = [];
        list.forEach(notifyTai);
    };
    webSocket.onmessage = (event) => {
        console.log(event.data);
        if (event.data === 'sleep') {
            //  Tai：离开 / 锁屏 / 暂停 / 睡眠，结算当前网页并停止计时
            isSleep = true;
            endPage();
            console.log("Tai: away, stop counting");
        }
        else if (event.data === 'wake') {
            //  Tai：恢复计时，从现在起重新统计当前网页（不用等切换标签页）
            isSleep = false;
            console.log("Tai: back, count again");
            checkPage();
        }

    };
    webSocket.onclose = (event) => {
        isConnected = false;
        chrome.browserAction.setIcon({ path: 'icons/socket-inactive.png' });
        console.warn('Lost the connection to Tai');
        webSocket = null;
        startAutoReConnect();
    };
}

function startAutoReConnect() {
    clearInterval(autoReConnectIntervalId);
    autoReConnectIntervalId = setInterval(
        () => {
            if (!isConnected) {
                console.log("Connecting to Tai again")
                connect();
                reconnectFail++;
                //  达到重连失败阈值时进入睡眠状态
                if (reconnectFail >= RECONNECTFAIL_SLEEP && !isSleep) {
                    isSleep = true;
                    endPage();
                }
            }
        },
        TEN_SECONDS_MS
    );
}

/**
 * 保持心跳，防止插件掉线
 */
function keepAlive() {
    const keepAliveIntervalId = setInterval(
        () => {
            if (isConnected && webSocket) {
                console.log('ping');
                webSocket.send('ping');
            } else {
                clearInterval(keepAliveIntervalId);
            }
        },
        // It's important to pick an interval that's shorter than 30s, to
        // avoid that the service worker becomes inactive.
        TEN_SECONDS_MS
    );
}


//  Chrome functions

//  切换标签页、网页加载、切换窗口时马上检查一次，不等下一秒
chrome.tabs.onActivated.addListener(() => checkPage());
chrome.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
    if (tab.active) checkPage();
});
chrome.windows.onFocusChanged.addListener(() => checkPage());

/**
 * 用户正在看的标签页：有焦点的那个浏览器窗口里选中的那一个
 * @returns {Promise<ChromeTab|null>} null：浏览器不在前台
 */
function getFocusedTab() {
    return new Promise((resolve) => {
        chrome.windows.getLastFocused({}, (w) => {
            //  没有打开的窗口时会有 lastError，读一下避免报错
            if (chrome.runtime.lastError || !w || !w.focused) return resolve(null);
            chrome.tabs.query({ active: true, windowId: w.id }, (tabs) => {
                resolve(chrome.runtime.lastError || !tabs ? null : tabs[0] ?? null);
            });
        });
    });
}


//  Tai functions

/**
 * 看一眼用户现在在看哪个网页，和正在计时的不一样就结算、换成新的
 */
async function checkPage() {
    const check = ++lastCheck;
    const tab = await getFocusedTab();
    //  等结果时又开始了一次检查，以新的为准
    if (check !== lastCheck) return;
    const url = !isSleep && tab && tab.url ? tab.url : '';

    if (!url || !activePage || activePage.url !== url) {
        endPage();
        if (url) {
            activePage = { url, title: tab.title, icon: tab.favIconUrl, startTime: Date.now() };
        }
        return;
    }
    //  标题和图标在网页加载完才有
    activePage.title = tab.title || activePage.title;
    activePage.icon = tab.favIconUrl || activePage.icon;
    if (Date.now() - activePage.startTime >= RECORD_MS) {
        const page = activePage;
        const seconds = endPage();
        activePage = { ...page, startTime: page.startTime + seconds * 1000 };
    }
}

/**
 * 结算正在计时的网页并通知 Tai
 * @returns {Number} 记了多少秒
 */
function endPage() {
    if (!activePage) return 0;
    const { url: Url, title: Title, icon: Icon, startTime } = activePage;
    activePage = null;
    const Duration = Math.floor((Date.now() - startTime) / 1000);
    if (Duration <= 0) return 0;
    notifyTai({ Url, Title, Icon, Duration, ActiveTime: Math.floor(startTime / 1000) });
    return Duration;
}

/**
 * 通知Tai更新数据
 * @param {*} data 统计数据 { Url, Title, Icon, Duration, ActiveTime }
 */
function notifyTai(data) {
    console.log("notify", data);
    if (isConnected && webSocket) {
        webSocket.send(JSON.stringify(data));
    }
    else {
        notifyFailList.push(data);
        if (notifyFailList.length > FAIL_MAX) notifyFailList.shift();
        console.log("failList", notifyFailList)
    }
}