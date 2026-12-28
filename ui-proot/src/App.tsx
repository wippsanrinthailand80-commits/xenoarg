import { createSignal, For, Show } from "solid-js";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { CoreClientProot } from "./core";
// โลจิกหน้าจอทั้งหมดใช้ร่วมกับ UI ตัวเบาใน ui/src (framework-agnostic) ไม่เขียนซ้ำ
import {
  ackWarning,
  createInitialState,
  fetchModels,
  handleCoreEvent,
  handleKey,
  pickerItems,
  validateSelection,
  type UiState,
} from "../../ui/src/appLogic";
import type { KeyEvent } from "../../ui/src/keys";
import { filterCommands, slashMenuOpen } from "../../ui/src/menu";
import { strings, normalizeLang } from "../../ui/src/i18n";
import { modeInfo } from "../../ui/src/theme";
import { CLOSED_WARNING_TEXT, WARNING_BUTTON_LABEL } from "../../ui/src/warning";

const MODE_COLORS: Record<string, { fg: string; bg: string }> = {
  plan: { fg: "#38bdf8", bg: "#075985" },
  vibe: { fg: "#4ade80", bg: "#14532d" },
  build: { fg: "#fb923c", bg: "#7c2d12" },
};

function langFilePath(): string {
  const home = process.env.XENOARG_HOME || join(process.env.HOME || ".", ".xenoarg");
  return join(home, "ui-lang.json");
}
function loadSavedLang(): string | null {
  try {
    const p = langFilePath();
    if (!existsSync(p)) return null;
    return normalizeLang(JSON.parse(readFileSync(p, "utf-8"))?.lang);
  } catch {
    return null;
  }
}
function saveLang(lang: string): void {
  try {
    const p = langFilePath();
    mkdirSync(join(p, ".."), { recursive: true });
    writeFileSync(p, JSON.stringify({ lang }));
  } catch {
    /* ignore */
  }
}

function convertKey(e: any): KeyEvent | null {
  if (!e || e.eventType === "release") return null;
  const name = String(e.name ?? "");
  if (e.ctrl && name.toLowerCase() === "c") return { type: "ctrl-c" };
  switch (name) {
    case "tab":
      return { type: e.shift ? "shift-tab" : "tab" };
    case "return":
    case "enter":
      return { type: "enter" };
    case "escape":
    case "esc":
      return { type: "esc" };
    case "backspace":
      return { type: "backspace" };
    case "delete":
      return { type: "delete" };
    case "home":
      return { type: "home" };
    case "end":
      return { type: "end" };
    case "up":
      return { type: "up" };
    case "down":
      return { type: "down" };
    case "left":
      return { type: "left" };
    case "right":
      return { type: "right" };
    case "pageup":
      return { type: "pageup" };
    case "pagedown":
      return { type: "pagedown" };
  }
  if (e.meta && name.length === 1) return { type: "alt", ch: name.toLowerCase() };
  if (name === "space") return { type: "char", ch: " " };
  if (name.length === 1 && !e.ctrl && !e.meta) return { type: "char", ch: name };
  if (typeof e.sequence === "string" && e.sequence.length === 1 && !e.ctrl && !e.meta) {
    return { type: "char", ch: e.sequence };
  }
  return null;
}

export default function App(props: { renderer: any }) {
  const core = new CoreClientProot(process.env.XENOARG_CORE_BIN || "xenoarg");
  const state: UiState = createInitialState();
  const [tick, setTick] = createSignal(0);
  const bump = () => setTick((v) => v + 1);
  // อ่าน tick เพื่อสมัครรับการเปลี่ยนแปลง แล้วคืนค่าที่อ่านตอนนั้น (ใช้ใน accessor ของทุกส่วนที่แสดงผล)
  const read = () => tick();
  const scrollHolder: { el: any } = { el: null };
  let lastSavedLang = state.lang;
  let cleaned = false;

  const cleanup = () => {
    if (cleaned) return;
    cleaned = true;
    core.close();
    try {
      props.renderer.destroy();
    } catch {
      /* ignore */
    }
    setTimeout(() => process.exit(0), 80);
  };

  core.on("event", (ev: any) => {
    handleCoreEvent(state, ev);
    bump();
  });
  core.on("fatal", (err: Error) => {
    state.messages.push({
      role: "system",
      text: `เปิดแกน Xenoarg (${core.binPath}) ไม่ได้: ${err.message}`,
    });
    bump();
  });

  void (async () => {
    try {
      const st: any = await core.request("state", {});
      if (st) {
        if (typeof st.mode === "string") state.mode = st.mode;
        if (typeof st.provider === "string") state.provider = st.provider;
        if (typeof st.model === "string") state.model = st.model;
        if (typeof st.effort === "string") state.effort = st.effort;
        if (Array.isArray(st.providers)) state.providers = st.providers;
        if (typeof st.lang === "string") state.lang = normalizeLang(st.lang);
      }
    } catch {
      /* ยังแสดงหน้าว่างไว้ก่อน */
    }
    const saved = loadSavedLang();
    if (saved) state.lang = normalizeLang(saved) as UiState["lang"];
    lastSavedLang = state.lang;
    bump();
    if (state.provider && !state.model) {
      void fetchModels(state, core as any).then(() => {
        if (!state.model && state.models.length > 0) state.model = state.models[0];
        void validateSelection(state, core as any).then(bump);
        bump();
      });
    }
  })();

  props.renderer.keyInput.on("keypress", (e: any) => {
    const k = convertKey(e);
    if (!k) return;
    void handleKey(state, k, core as any).then(() => {
      if (state.lang !== lastSavedLang) {
        lastSavedLang = state.lang;
        saveLang(state.lang);
      }
      try {
        const el = scrollHolder.el;
        if (el && k.type === "home") el.scrollTop = 0;
        else if (el && k.type === "end") el.scrollTop = Number.MAX_SAFE_INTEGER;
        else if (el && k.type === "pageup") el.scrollBy?.(-12);
        else if (el && k.type === "pagedown") el.scrollBy?.(12);
      } catch {
        /* ignore */
      }
      bump();
      if (state.shouldQuit) cleanup();
    });
  });
  props.renderer.on?.("resize", bump);

  const mc = () => MODE_COLORS[state.mode] ?? MODE_COLORS.vibe!;
  const info = () => modeInfo(state.mode);
  const t = () => strings(state.lang);
  const termW = () => {
    read();
    const w = props.renderer.width || state.width || 80;
    state.width = w;
    return w;
  };
  const termH = () => {
    read();
    const h = props.renderer.height || state.height || 24;
    state.height = h;
    return h;
  };

  return (
    <box flexDirection="column" width="100%" height="100%" backgroundColor="#0a0a0e">
      {/* หัวจอ */}
      <box flexDirection="row" height={1} flexShrink={0} paddingLeft={1} paddingRight={1}>
        <text fg={mc().fg} bold>
          ▣ XENOARG
        </text>
        <text fg="#6b6b76">{() => {
          read();
          return ` · ${state.sessionId ? state.sessionId.slice(-8) : "-"} `;
        }}</text>
        <box flexGrow={1} />
        <text fg="#6b6b76">{() => {
          read();
          return t().tabHint;
        }}</text>
      </box>

      {/* แจ้งเตือนชั่วคราว */}
      <Show when={() => {
        read();
        return state.notice || undefined;
      }}>
        <box height={1} flexShrink={0} backgroundColor="#854d0e" paddingLeft={1}>
          <text fg="#fef9c3">{() => {
            read();
            return state.notice ?? "";
          }}</text>
        </box>
      </Show>

      <box flexDirection="row" flexGrow={1} minHeight={0}>
        <box flexDirection="column" flexGrow={1} minWidth={0}>
          <scrollbox
            ref={(el: any) => {
              scrollHolder.el = el;
            }}
            flexGrow={1}
            stickyScroll={true}
            stickyStart="bottom"
            paddingLeft={1}
            paddingRight={1}
          >
            <Show when={() => {
              read();
              return state.messages.length === 0;
            }}>
              <box flexDirection="column" marginBottom={1}>
                <text fg={mc().fg} bold>
                  ▣ XENOARG <span fg="#a1a1aa">{() => {
                    read();
                    return t().welcome1;
                  }}</span>
                </text>
                <text fg="#a1a1aa">{() => {
                  read();
                  return t().welcome2;
                }}</text>
                <text fg="#a1a1aa">{() => {
                  read();
                  return t().welcome3;
                }}</text>
                <Show when={() => {
                  read();
                  return !state.provider;
                }}>
                  <text fg="#f59e0b">{() => {
                    read();
                    return t().noProvider;
                  }}</text>
                </Show>
              </box>
            </Show>
            {() => {
              read();
              return state.messages.map((m) => <MessageView m={m} read={read} />);
            }}
          </scrollbox>

          {/* เมนู slash */}
          <Show when={() => {
            read();
            return slashMenuOpen(state.input) && !state.picker && state.overlay === "none";
          }}>
            <box flexDirection="column" flexShrink={0} paddingLeft={1}>
              {() => {
                read();
                return filterCommands(state.input)
                  .slice(0, 6)
                  .map((c, i) => (
                    <text fg={mc().fg} bold>
                      {() => {
                        read();
                        const sel = i === state.slashIndex;
                        return `${sel ? "›" : " "} ${c.name}  ${state.lang === "en" && c.descEn ? c.descEn : c.description}`;
                      }}
                    </text>
                  ));
              }}
            </box>
          </Show>

          {/* กล่องพิมพ์ */}
          <box
            flexShrink={0}
            width={Math.max(10, termW() - 2)}
            border={true}
            borderStyle="rounded"
            borderColor={mc().fg}
            paddingLeft={1}
            paddingRight={1}
            marginLeft={1}
            marginRight={1}
          >
            <box flexDirection="row">
              <text fg={mc().fg}>❯ </text>
              <text>{() => {
                read();
                return state.input.slice(0, state.cursor);
              }}</text>
              <text fg="#0a0a0e" bg="#e5e5e5">
                {() => {
                  read();
                  return state.input[state.cursor] ?? " ";
                }}
              </text>
              <text>{() => {
                read();
                return state.input.slice(state.cursor + 1);
              }}</text>
            </box>
          </box>

          <box height={1} flexShrink={0} paddingLeft={1}>
            <text fg="#55555e">{() => {
              read();
              return t().promptHint;
            }}</text>
          </box>
        </box>

        {/* Sidebar บริบท (จอกว้างเท่านั้น) */}
        <Show when={() => termW() >= 96}>
          <box
            width={30}
            flexShrink={0}
            border={["left"]}
            borderColor="#26262e"
            paddingLeft={1}
            paddingTop={1}
            flexDirection="column"
          >
            <text bold fg="#e5e5e5">{() => {
              read();
              return t().sidebarTitle;
            }}</text>
            <text> </text>
            <text>
              <span fg="#71717a">{() => {
                read();
                return `${t().sidebarMode} `;
              }}</span>
              <span fg={mc().fg}>{() => {
                read();
                return info().name;
              }}</span>
            </text>
            <text>
              <span fg="#71717a">provider </span>
              <span>{() => {
                read();
                return state.provider || "-";
              }}</span>
            </text>
            <text>
              <span fg="#71717a">{() => {
                read();
                return `${t().sidebarModel} `;
              }}</span>
              <span>{() => {
                read();
                return state.model || t().noModel;
              }}</span>
            </text>
            <text>
              <span fg="#71717a">effort </span>
              <span>{() => {
                read();
                return state.effort;
              }}</span>
            </text>
            <text> </text>
            <text>
              <span fg="#71717a">{() => {
                read();
                return `${t().sidebarSession} `;
              }}</span>
              <span>{() => {
                read();
                return state.sessionId ? state.sessionId.slice(-8) : "-";
              }}</span>
            </text>
            <text>
              <span fg="#71717a">{() => {
                read();
                return `${t().sidebarTools} `;
              }}</span>
              <span>{() => {
                read();
                return state.messages.filter((m) => m.role === "tool").length;
              }}</span>
            </text>
            <text>
              <span fg="#71717a">{() => {
                read();
                return `${t().sidebarStatus} `;
              }}</span>
              <span fg={state.busy ? "#f59e0b" : "#4ade80"}>{() => {
                read();
                return state.busy ? `● ${t().working}` : t().ready;
              }}</span>
            </text>
          </box>
        </Show>
      </box>

      {/* แถบสถานะล่างสุด แสดงตลอด */}
      <box height={1} flexShrink={0} backgroundColor={mc().bg} paddingLeft={1}>
        <text fg="#ffffff" bold>
          {() => {
            read();
            return ` ${info().name} · ${state.provider || "-"} · ${state.model || t().noModel} · effort:${state.effort}${state.busy ? ` ● ${t().working}` : ""}${state.stepInfo ? ` · ${state.stepInfo}` : ""}`;
          }}
        </text>
      </box>

      {/* หน้าต่างซ้อน: mount ตลอดแล้วสลับเนื้อหาใน accessor (คอมโพเนนต์ฝั่ง OpenTUI ถูกสร้างครั้งเดียวตอนเปิดโปรแกรม) */}
      <DialogView state={state} read={read} termW={termW} termH={termH} bump={bump} />
    </box>
  );
}

function MessageView(props: { m: UiState["messages"][number]; read: () => number }) {
  const m = props.m;
  if (m.role === "user") {
    return (
      <box border={["left"]} borderColor="#38bdf8" backgroundColor="#17202a" paddingLeft={1} marginBottom={1}>
        <text>{() => {
          props.read();
          return m.text;
        }}</text>
      </box>
    );
  }
  if (m.role === "subagent") {
    return (
      <box paddingLeft={1} marginBottom={1}>
        <text fg="#c084fc">{() => {
          props.read();
          return `@ ${m.text}`;
        }}</text>
      </box>
    );
  }
  if (m.role === "system" || m.role === "tool") {
    return (
      <box paddingLeft={1}>
        <text fg="#8b8b93">{() => {
          props.read();
          return m.text;
        }}</text>
      </box>
    );
  }
  return (
    <box paddingLeft={1} marginBottom={1}>
      <text>{() => {
        props.read();
        return m.text;
      }}</text>
    </box>
  );
}

function DialogView(props: {
  state: UiState;
  read: () => number;
  termW: () => number;
  termH: () => number;
  bump: () => void;
}) {
  const state = props.state;
  const tt = strings(state.lang);
  const dialogW = Math.min(78, Math.max(30, Math.floor(props.termW() * 0.72)));
  // คอมโพเนนต์นี้ถูกสร้างครั้งเดียว: ทุกการสลับหน้าต่างต้องอยู่ใน accessor นี้เท่านั้น
  return () => {
    props.read();
    return renderContent();
  };

  function renderContent() {
  const wrap = (title: any, color: string, children: any) => (
    <box
      position="absolute"
      left={0}
      top={0}
      width={props.termW()}
      height={props.termH()}
      justifyContent="center"
      alignItems="center"
      zIndex={60}
      backgroundColor="#000000"
    >
      <box
        width={dialogW}
        border={true}
        borderStyle="rounded"
        borderColor={color}
        backgroundColor="#101016"
        padding={1}
        flexDirection="column"
      >
        <text bold fg={color}>
          {title}
        </text>
        {children}
      </box>
    </box>
  );

  if (state.overlay === "warning") {
    return wrap(tt.warningTitle, "#f59e0b", (
      <>
        <text>{CLOSED_WARNING_TEXT}</text>
        <box flexDirection="row" justifyContent="flex-end" marginTop={1}>
          <box
            backgroundColor="#f59e0b"
            paddingLeft={1}
            paddingRight={1}
            onMouseDown={() => {
              ackWarning(state);
              props.bump();
            }}
          >
            <text fg="#000000" bold>
              {`[ ${WARNING_BUTTON_LABEL} ]`}
            </text>
          </box>
        </box>
      </>
    ));
  }

  if (state.overlay === "subagents") {
    return wrap(tt.subagentsTitle, "#c084fc", (
      <>
        {() => {
          props.read();
          const d = state.subagents;
          if (!d) return [<text fg="#a1a1aa">{tt.pickerLoading}</text>];
          const lines: any[] = [
            <text fg="#c084fc" bold>{tt.subagentsActive(d.active, d.max)}</text>,
            <text> </text>,
          ];
          if (d.sessions.length === 0) {
            lines.push(<text fg="#a1a1aa">{tt.subagentsEmpty}</text>);
          } else {
            for (const s of d.sessions.slice(0, 10)) {
              const when = s.updated > 0 ? new Date(s.updated * 1000).toLocaleString(state.lang === "en" ? "en-US" : "th-TH") : "-";
              lines.push(<text>{`- ${s.id.slice(-14)} · ${tt.subagentsMessages(s.messages)} · ${when}`}</text>);
              if (s.title) lines.push(<text fg="#a1a1aa">{`  ${s.title}`}</text>);
            }
            if (d.sessions.length > 10) lines.push(<text fg="#71717a">{`(+${d.sessions.length - 10})`}</text>);
          }
          lines.push(<text fg="#71717a">{tt.subagentsHint}</text>);
          return lines;
        }}
      </>
    ));
  }

  if (state.overlay === "confirm" && state.pendingConfirm) {
    return wrap(tt.confirmTitle, "#f59e0b", (
      <>
        <text>{state.pendingConfirm.prompt}</text>
        <text fg="#a1a1aa">{tt.confirmYesNo}</text>
      </>
    ));
  }

  if (state.overlay === "ask" && state.pendingAsk) {
    return wrap(tt.askTitle, "#38bdf8", (
      <>
        <text>{state.pendingAsk.question}</text>
        <text>{() => {
          props.read();
          return `> ${state.askBuffer}`;
        }}</text>
        <text fg="#71717a">{tt.askHint}</text>
      </>
    ));
  }

  if (state.overlay === "localask") {
    return wrap(tt.localAskTitle, "#c084fc", (
      <>
        <text>{tt.localAskBody}</text>
        <text>{() => {
          props.read();
          return `> ${state.askBuffer}`;
        }}</text>
      </>
    ));
  }

  if (state.overlay === "help") {
    return wrap(tt.helpTitle, "#38bdf8", (
      <>
        {() => {
          props.read();
          const maxBody = Math.max(3, Math.floor(props.termH() * 0.72) - 3);
          const maxStart = Math.max(0, tt.helpLines.length - maxBody);
          if (state.helpScroll > maxStart) state.helpScroll = maxStart;
          if (state.helpScroll < 0) state.helpScroll = 0;
          return tt.helpLines
            .slice(state.helpScroll, state.helpScroll + maxBody)
            .map((l) => <text>{l || " "}</text>);
        }}
        <text fg="#71717a">{tt.helpScroll}</text>
      </>
    ));
  }

  if (state.picker) {
    const pickerTitle = () => {
      props.read();
      const kind = state.picker!.kind;
      return kind === "provider"
        ? tt.pickerProvider
        : kind === "model"
          ? `${tt.pickerModel} · ${state.provider}${state.modelsLoading ? " …" : ""}`
          : kind === "lang"
            ? tt.pickerLang
            : tt.pickerEffort;
    };
    const shownItems = () => {
      props.read();
      const items = pickerItems(state);
      const maxShow = 10;
      let start = 0;
      if (items.length > maxShow) {
        start = Math.max(0, Math.min(state.picker!.index - Math.floor(maxShow / 2), items.length - maxShow));
      }
      return items.slice(start, start + maxShow).map((it) => ({
        label: it.label,
        hint: it.hint,
        globalIndex: start + items.indexOf(it),
      }));
    };
    return wrap(pickerTitle, "#4ade80", (
      <>
        <Show when={() => {
          props.read();
          return pickerItems(state).length === 0;
        }}>
          <text fg="#a1a1aa">{() => {
            props.read();
            return state.modelsLoading ? tt.pickerLoading : tt.pickerEmpty;
          }}</text>
        </Show>
        {() =>
          shownItems().map((it) => (
            <text fg="#d4d4d8">
              {() => {
                props.read();
                const sel = it.globalIndex === state.picker!.index;
                return `${sel ? "›" : " "} ${it.label}${it.hint ? `  (${it.hint})` : ""}`;
              }}
            </text>
          ))
        }
        <text fg="#71717a">{tt.pickerHint}</text>
      </>
    ));
  }

    return null;
  }
}
