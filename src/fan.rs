//! Fan tab (DESIGN.md: Settings `fan_*`, Flow, Module interfaces, Web API `GET /api/fan`): the fan target temperature of /dev/icc_fan (port of SMP sm_fan.c) and
//! the SoC/CPU/M.2 temperatures for its chart. No thread while `fan_on` is false.
use crate::config::{Settings, FAN_STOCK};
use crate::web::State;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::ffi::{c_void, CStr};
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

const DEVICE: &str = "/dev/icc_fan";
const GET: libc::c_ulong = 0xC01C_8F08;
const SET: libc::c_ulong = 0xC01C_8F07;
/// The 28-byte profile; byte 2 = selector (0), byte 5 = the target in degrees C.
const PROFILE: usize = 28;
const TARGET: usize = 5;
const STOCK_PATH: &str = "/data/krakenmount/fan_stock";
const TICK: Duration = Duration::from_secs(3);
const REAPPLY: Duration = Duration::from_secs(15);
/// 10 min of SoC samples at TICK.
const HISTORY: usize = 200;

/// A fan thread runs (claimed with compare_exchange).
static THREAD: AtomicBool = AtomicBool::new(false);
/// main::wait_ready returned (ShadowMount+ writes the same byte): no thread before.
static READY: AtomicBool = AtomicBool::new(false);

struct Live {
    /// What this run last wrote; None = nothing, or the stock value was written back.
    applied: Option<u8>,
    /// This run's stock value (fan_stock), found before its first write.
    stock: Option<u8>,
    soc: Option<i32>,
    cpu: Option<i32>,
    m2: Option<i32>,
    history: VecDeque<Option<i32>>,
    /// restore_on_stop wrote the stock value: no more writes until exit.
    stopped: bool,
    /// The last write read back as `applied` (false: written, not confirmed; the next decision writes again).
    confirmed: bool,
}

static LIVE: Mutex<Live> =
    Mutex::new(Live { applied: None, stock: None, soc: None, cpu: None, m2: None, history: VecDeque::new(), stopped: false, confirmed: false });

fn live() -> std::sync::MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

/// Opens the device, runs `f` on its fd, closes it.
fn with_device<T>(f: impl FnOnce(i32) -> io::Result<T>) -> io::Result<T> {
    let path = std::ffi::CString::new(DEVICE).expect("no NUL");
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDWR | libc::O_DIRECT) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let r = f(fd);
    unsafe { libc::close(fd) };
    r
}

fn profile(fd: i32) -> io::Result<[u8; PROFILE]> {
    let mut p = [0u8; PROFILE]; // selector byte 2 = 0
    if unsafe { libc::ioctl(fd, GET, p.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(p)
}

/// The current target.
fn get() -> io::Result<u8> {
    with_device(|fd| Ok(profile(fd)?[TARGET]))
}

/// SMP set_fan_target: read-modify-write of the target byte, then read back. Returns the previous target;
/// an error says whether the SET itself went through (then the target may be active: restore it later).
fn set(target: u8) -> Result<u8, (io::Error, bool)> {
    let mut written = false;
    with_device(|fd| {
        let mut p = profile(fd)?;
        let prev = p[TARGET];
        if prev == target {
            return Ok(prev);
        }
        p[TARGET] = target;
        if unsafe { libc::ioctl(fd, SET, p.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        written = true;
        match profile(fd)?[TARGET] {
            t if t == target => Ok(prev),
            t => Err(io::Error::other(format!("read back {t}"))),
        }
    })
    .map_err(|e| (e, written))
}

/// The recorded stock value, else FAN_STOCK.
fn saved_stock() -> u8 {
    std::fs::read_to_string(STOCK_PATH)
        .ok()
        .and_then(|t| t.trim().parse().ok())
        .filter(|t| (50..=FAN_STOCK).contains(t))
        .unwrap_or(FAN_STOCK)
}

/// Before the first write of a run: the current target is the stock value (recorded in fan_stock)
/// unless it is one the settings ask for.
/// ponytail: "ours" = a target in the settings, so a run that never restored (crash, power cut) is
/// not taken for stock; a target the user changed since then is. Upgrade: record what was written.
/// A failed read gives None: the write's own previous value (set) is used instead.
fn find_stock(s: &Settings) -> Option<u8> {
    match get() {
        Ok(c) => Some(stock_of(c, s)),
        Err(e) => {
            log!("fan {DEVICE}: read the stock value: {e}");
            None
        }
    }
}

/// `cur`, the target before our first write, as the stock value (recorded), unless it is one of ours.
fn stock_of(cur: u8, s: &Settings) -> u8 {
    let ours = cur == s.fan_target || s.fan_games.iter().any(|g| g.rsplit_once('=').is_some_and(|(_, t)| t == cur.to_string()));
    if !(50..=FAN_STOCK).contains(&cur) || (ours && cur != FAN_STOCK) {
        return saved_stock();
    }
    if saved_stock() != cur {
        match std::fs::write(STOCK_PATH, format!("{cur}\n")) {
            Ok(()) => log!("fan: stock target {cur} C recorded in {STOCK_PATH}"),
            Err(e) => log!("fan: write {STOCK_PATH} ({cur}): {e}"),
        }
    }
    cur
}

/// Writes `target` (50..91 only) and sets `applied`; false when not written.
fn write(l: &mut Live, s: &Settings, target: u8, why: &str) -> bool {
    if l.stopped || !(50..=FAN_STOCK).contains(&target) {
        return false;
    }
    if l.stock.is_none() {
        l.stock = find_stock(s);
    }
    match set(target) {
        Ok(prev) => {
            if l.stock.is_none() {
                l.stock = Some(stock_of(prev, s));
            }
            log!("fan {DEVICE}: target {prev} C -> {target} C ({why})");
            l.applied = Some(target);
            l.confirmed = true;
            true
        }
        Err((e, written)) => {
            log!("fan {DEVICE}: set {target} C ({why}): {e}");
            if written {
                l.applied = Some(target);
                l.confirmed = false;
            }
            false
        }
    }
}

/// Writes the stock value back when this run wrote a target.
fn restore(l: &mut Live, s: &Settings, why: &str) -> bool {
    if l.applied.is_none() {
        return true;
    }
    let stock = l.stock.unwrap_or_else(saved_stock);
    let ok = write(l, s, stock, why);
    if ok {
        l.applied = None;
    }
    ok
}

#[derive(PartialEq, Debug)]
enum Want {
    Target(u8),
    /// "Default": the stock value.
    Stock,
    /// Scope "games" and no game runs.
    Idle,
}

/// What the fan target should be with `tid` running (None = the menu).
fn want(s: &Settings, tid: Option<&str>) -> Want {
    if s.fan_scope != "always" && tid.is_none() {
        return Want::Idle;
    }
    match s.fan_target_for(tid) {
        FAN_STOCK => Want::Stock,
        t => Want::Target(t),
    }
}

type SocTemp = unsafe extern "C" fn(i32, *mut i32) -> i32;
type CpuTemp = unsafe extern "C" fn(*mut i32) -> i32;

/// A libkernel function by name; None (logged once, by sensors()) when missing: no link dependency.
fn sym(name: &CStr) -> Option<*mut c_void> {
    let f = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if f.is_null() {
        log!("fan: dlsym {}: missing, no reading", name.to_string_lossy());
        return None;
    }
    Some(f)
}

fn sensors() -> &'static (Option<SocTemp>, Option<CpuTemp>) {
    static S: OnceLock<(Option<SocTemp>, Option<CpuTemp>)> = OnceLock::new();
    S.get_or_init(|| unsafe {
        (
            sym(c"sceKernelGetSocSensorTemperature").map(|f| std::mem::transmute::<*mut c_void, SocTemp>(f)),
            sym(c"sceKernelGetCpuTemperature").map(|f| std::mem::transmute::<*mut c_void, CpuTemp>(f)),
        )
    })
}

/// (SoC, CPU, M.2 slot) in degrees C; an empty M.2 slot reads below 20.
fn sample() -> (Option<i32>, Option<i32>, Option<i32>) {
    let (soc, cpu) = *sensors();
    let soc = |ch: i32| soc.and_then(|f| {
        let mut t = 0;
        (unsafe { f(ch, &mut t) } == 0).then_some(t)
    });
    let cpu = cpu.and_then(|f| {
        let mut t = 0;
        (unsafe { f(&mut t) } == 0).then_some(t)
    });
    (soc(0), cpu, soc(2).filter(|t| *t >= 20))
}

/// After main::wait_ready: allows the fan thread and starts it when `fan_on`.
pub fn ready(state: &Arc<State>) {
    READY.store(true, Ordering::Release);
    sync(state);
}

/// Starts the fan thread when ready, `fan_on` and none runs; it stops by itself once `fan_on` is false.
pub fn sync(state: &Arc<State>) {
    if READY.load(Ordering::Acquire) && state.settings.lock().unwrap().fan_on && THREAD.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        let state = Arc::clone(state);
        std::thread::spawn(move || run(&state));
    }
}

fn run(state: &State) {
    log!("fan: started");
    let mut check = Instant::now(); // the last read-back
    let mut hold: Option<Instant> = None; // after a failed write: no write before this
    let mut tries = 0; // failed restores after fan_on turned false
    let mut last: Option<Option<String>> = None; // the game of the last decision (Some(None) = menu)
    loop {
        let s = state.settings.lock().unwrap().clone();
        if !s.fan_on {
            let mut l = live();
            // A failed restore is retried every tick for a minute (fan_on re-read each time, so an
            // off->on is not held up); then `applied` and `stock` stay for restore_on_stop to try once more.
            if restore(&mut l, &s, "fan control disabled") {
                l.stock = None;
            } else if tries < 20 {
                tries += 1;
                drop(l);
                std::thread::sleep(TICK);
                continue;
            }
            tries = 0;
            (l.soc, l.cpu, l.m2) = (None, None, None);
            l.history.clear();
            drop(l);
            THREAD.store(false, Ordering::Release);
            // An off->on during this exit: sync saw the flag taken and started nothing.
            if !state.settings.lock().unwrap().fan_on || THREAD.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
                log!("fan: stopped");
                return;
            }
            continue;
        }
        tries = 0;
        let (soc, cpu, m2) = sample();
        // ponytail: "a game runs" = a title in `running` (the games Kraken Mount registered or watches);
        // any other game counts as the menu.
        // A game (CUSA/PPSA) before a homebrew that stays running beside it (as State::game_running).
        let tid = state.running.lock().unwrap().iter().min_by_key(|t| (crate::scan::homebrew(t), t.as_str())).cloned();
        let mut l = live();
        (l.soc, l.cpu, l.m2) = (soc, cpu, m2);
        l.history.push_back(soc);
        if l.history.len() > HISTORY {
            l.history.pop_front();
        }
        if hold.is_none_or(|t| Instant::now() >= t) {
            let why = tid.as_deref().unwrap_or("menu");
            // A game start or exit writes again even with the same value: the console may reset it on launch.
            let moved = last.as_ref() != Some(&tid);
            last = Some(tid.clone());
            let ok = match want(&s, tid.as_deref()) {
                Want::Target(t) if moved || l.applied != Some(t) || !l.confirmed => write(&mut l, &s, t, why),
                Want::Target(t) if s.fan_reapply && check.elapsed() >= REAPPLY => {
                    check = Instant::now();
                    match get() {
                        Ok(c) if c == t => true,
                        Ok(c) => write(&mut l, &s, t, &format!("{why}, re-applied over {c} C")),
                        Err(e) => {
                            log!("fan {DEVICE}: read back {t} C: {e}");
                            true
                        }
                    }
                }
                Want::Stock => restore(&mut l, &s, "default target"),
                Want::Idle if s.fan_restore_exit => restore(&mut l, &s, "game exited"),
                _ => true,
            };
            hold = (!ok).then(|| Instant::now() + REAPPLY);
        }
        drop(l);
        std::thread::sleep(TICK);
    }
}

/// GET /api/fan. Without the thread: `enabled` false, no temperatures, no history.
pub fn status() -> Value {
    // ponytail: a failing device is not logged here (polled every 3 s); the thread logs its own errors.
    let current = get().ok();
    let l = live();
    json!({
        "enabled": THREAD.load(Ordering::Acquire),
        "current": current,
        "stock": l.stock.unwrap_or_else(saved_stock),
        "applied": l.applied,
        "other": l.applied.is_some_and(|a| current.is_some_and(|c| c != a)),
        "soc": l.soc,
        "cpu": l.cpu,
        "m2": l.m2,
        "history": l.history,
        "interval": TICK.as_secs(),
    })
}

/// Before Kraken Mount exits: with `fan_restore_stop`, the stock value back and no more writes.
pub fn restore_on_stop(s: &Settings) {
    if s.fan_restore_stop {
        let mut l = live();
        restore(&mut l, s, "Kraken Mount stops");
        l.stopped = true;
    }
}
