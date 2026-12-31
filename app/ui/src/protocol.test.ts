import { describe, expect, it } from "vitest";
import { normalizeBrief, normalizeSession, normalizeWorkspace, runningAgent } from "./protocol";
import type { Blocked, BriefInfo, Event, IssueRef, MessageInfo, Request, Response, SessionInfo, WorkspaceInfo } from "./protocol";

const plan1 = {
  id: "ab12cd34",
  name: "s1",
  agent: "shell",
  cwd: "/tmp",
  state: "idle",
  socket: "/x.sock",
  agent_session_id: null,
};

describe("normalizeSession", () => {
  it("fills Plan-2 fields on a Plan-1 session", () => {
    const s: SessionInfo = normalizeSession(plan1 as Parameters<typeof normalizeSession>[0]);
    expect(s.done).toBe(false);
    expect(s.workspace).toBeNull();
    expect(s.parent).toBeNull();
    expect(s.position).toBeNull();
    expect(s.agent_cwd).toBeNull();
    expect(s.activity).toBeNull();
    expect(s.running).toBeNull();
    expect(s.agent_session_cwd).toBeNull();
    expect(s.created_at).toBeNull();
    expect(s.question).toBeNull();
  });
  it("fills the orchestrator fields", () => {
    const s: SessionInfo = normalizeSession(plan1 as Parameters<typeof normalizeSession>[0]);
    expect(s.orchestrator).toBe(false);
    // Before there was a choice, every orchestrator decided.
    expect(s.answers).toBe(true);
    expect(s.told).toBeNull();
    expect(s.prompted).toBeNull();
    expect(s.run).toBe(0);
    expect(s.instructions).toBeNull();
    expect(s.instructions_hash).toBeNull();
    const told = { orchestrator: false, by: "ab12cd34", by_name: "lead" };
    expect(normalizeSession({ ...plan1, answers: false } as Parameters<typeof normalizeSession>[0]).answers).toBe(false);
    expect(normalizeSession({ ...plan1, told } as Parameters<typeof normalizeSession>[0]).told).toEqual({ ...told, answers: true, by_decides: true, instructions: null });
  });
  it("fills what a service without registered questions leaves out", () => {
    const s = normalizeSession(plan1 as Parameters<typeof normalizeSession>[0]);
    expect([s.asked, s.waiting_since, s.dialog, s.dialogs, s.dialogs_in_terminal, s.dialogs_background]).toEqual([[], null, 0, 0, 0, 0]);
    const q = { number: 1, text: "Which?", at: 2, stage: "open" };
    expect(normalizeSession({ ...plan1, asked: [q] } as Parameters<typeof normalizeSession>[0]).asked).toEqual([{ ...q, steps: [], about: null, about_name: null, context: null }]);
    const question = { line: "Which?", text: "Which?" };
    expect(normalizeSession({ ...plan1, question } as Parameters<typeof normalizeSession>[0]).question).toEqual({ ...question, context: null });
  });
  it("runningAgent falls back to agent", () => {
    const s = normalizeSession(plan1 as Parameters<typeof normalizeSession>[0]);
    expect(runningAgent(s)).toBe("shell");
    expect(runningAgent({ ...s, running: "claude" })).toBe("claude");
  });
  it("keeps given values", () => {
    const s = normalizeSession({ ...plan1, done: true, position: { x: 1, y: 2 } } as Parameters<typeof normalizeSession>[0]);
    expect(s.done).toBe(true);
    expect(s.position).toEqual({ x: 1, y: 2 });
  });
});

describe("new JSON shapes", () => {
  const ws: WorkspaceInfo = { id: "default", name: "default", folder: "/tmp", tidy: false };
  it("round-trips", () => {
    const session = normalizeSession(plan1 as Parameters<typeof normalizeSession>[0]);
    const ev: Event[] = [
      { type: "session_updated", session },
      { type: "workspace_added", workspace: ws },
    ];
    expect((JSON.parse(JSON.stringify(ev)) as Event[]).map((e) => e.type)).toEqual(["session_updated", "workspace_added"]);
    const req: Request = { op: "set_position", id: "ab12cd34", position: { x: 10, y: -4 } };
    expect(JSON.parse(JSON.stringify(req))).toEqual(req);
    const reqs: Request[] = [
      { op: "list_workspaces" },
      { op: "create_workspace", name: "w", folder: "/tmp" },
      { op: "set_done", id: "a", done: true },
      { op: "set_title", id: "a", title: "PDF layout" },
      { op: "set_unsent", id: "a", unsent: true },
      { op: "set_tidy", workspace: "w", tidy: true },
      { op: "create", name: "n", agent: "shell", cwd: "/tmp", workspace: null, parent: null, position: null },
    ];
    expect(JSON.parse(JSON.stringify(reqs))).toEqual(reqs);
    const res: Response[] = [
      { type: "workspaces", workspaces: [ws] },
      { type: "workspace_created", workspace: ws },
    ];
    expect(JSON.parse(JSON.stringify(res))).toEqual(res);
  });
});

describe("normalizeWorkspace", () => {
  it("fills tidy: false on a Plan-4 workspace and keeps a given one", () => {
    expect(normalizeWorkspace({ id: "w", name: "W", folder: "/f" })).toEqual({ id: "w", name: "W", folder: "/f", tidy: false });
    expect(normalizeWorkspace({ id: "w", name: "W", folder: "/f", tidy: true }).tidy).toBe(true);
  });
});

describe("message shapes", () => {
  it("round-trips", () => {
    const message: MessageInfo = {
      id: 7,
      from: "ab12cd34",
      from_name: "main",
      to: null,
      to_name: "outsider",
      text: "hi",
      summary: null,
      at: 1700000000000,
      read: false,
    };
    const ev: Event = { type: "message", message };
    const reqs: Request[] = [
      { op: "agent_started", id: "ab12cd34", agent: "claude" },
      { op: "list_messages" },
      { op: "hook", id: "a", payload: {}, agent: "claude" },
    ];
    const res: Response = { type: "messages", messages: [message] };
    expect(JSON.parse(JSON.stringify([ev, res, reqs]))).toEqual([ev, res, reqs]);
  });
});

describe("v4 shapes", () => {
  it("round-trips status and warnings", () => {
    const req: Request = { op: "status" };
    const res: Response = { type: "status", warnings: ["a"] };
    const ev: Event = { type: "warnings", warnings: [] };
    expect(JSON.parse(JSON.stringify([req, res, ev]))).toEqual([req, res, ev]);
  });
});

describe("v21 shapes", () => {
  it("round-trips sub-issues", () => {
    const reqs: Request[] = [
      { op: "list_sub_issues", workspace: "w", key: "#11" },
      { op: "drop_sub_briefs", workspace: "w" },
      { op: "create_for_issue", workspace: "w", key: "#11", lead: ["#12"] },
    ];
    const issue = { key: "#12", title: "T", url: "u", updated_at: "" };
    const res: Response = { type: "sub_issues", list: { issues: [{ issue, start: "It.", about: null, writing: true }], elsewhere: 1 } };
    const ev: Event = { type: "sub_brief", workspace: "w", key: "#12", about: null };
    expect(JSON.parse(JSON.stringify([reqs, res, ev]))).toEqual([reqs, res, ev]);
  });
});

describe("v6 shapes", () => {
  it("round-trips issues and briefs", () => {
    const issue: IssueRef = { key: "#799", title: "T", url: "https://x/799", open: true, subs: { done: 1, total: 2 } };
    const blocked: Blocked = { reason: "has_issue", issue };
    const brief: BriefInfo = { session: "a" };
    const reqs: Request[] = [
      { op: "list_issues", workspace: "w" },
      { op: "start_issue", id: "a", key: "#858", unsent: true },
      { op: "start_issue", id: "a", key: "#858", unsent: false, replace: "#799" },
      { op: "create_for_issue", workspace: "w", key: "#858", position: { x: 1, y: 2 } },
      { op: "create_for_issue", workspace: "w", key: "#858", parent: "a", anyway: true },
      { op: "unlink_issue", id: "a" },
      { op: "accept_suggestion", id: "a" },
      { op: "dismiss_suggestion", id: "a" },
      { op: "refresh_brief", id: "a" },
      { op: "list_briefs" },
      { op: "set_brief_writer", writer: "claude" },
      { op: "get_brief_settings" },
    ];
    const res: Response[] = [
      { type: "issues", list: { workspace: "w", problem: "no_tool" } },
      { type: "blocked", blocked },
      { type: "blocked", blocked: { reason: "working" } },
      { type: "blocked", blocked: { reason: "already_on", session: "b", name: "web-858", issue } },
      { type: "briefs", briefs: [brief] },
      { type: "brief_settings", settings: { writer: "apple" } },
    ];
    const evs: Event[] = [
      { type: "brief", brief },
      { type: "brief_settings_changed", settings: { writer: "apple", apple_problem: null } },
    ];
    expect(JSON.parse(JSON.stringify([reqs, res, evs]))).toEqual([reqs, res, evs]);
  });
  it("parses JSON strings copied from the Rust tests", () => {
    const blocked = JSON.parse(
      '{"type":"blocked","blocked":{"reason":"has_issue","issue":{"key":"#799","title":"T","url":"https://x/799","open":true,"subs":null}}}',
    ) as Response;
    expect(blocked.type === "blocked" && blocked.blocked.reason === "has_issue" && blocked.blocked.issue.key).toBe("#799");
    const ev = JSON.parse('{"type":"brief","brief":{"session":"a"}}') as Event;
    expect(ev.type === "brief" && ev.brief.session).toBe("a");
    expect(ev.type === "brief" && ev.brief.so_far).toBeUndefined();
    const changed = JSON.parse('{"type":"brief_settings_changed","settings":{"writer":"claude"}}') as Event;
    expect(changed.type === "brief_settings_changed" && changed.settings.writer).toBe("claude");
    const start = JSON.parse('{"op":"start_issue","id":"a","key":"#858","unsent":true}') as Request;
    expect(start).toEqual({ op: "start_issue", id: "a", key: "#858", unsent: true });
  });
});

describe("v9 shapes", () => {
  it("round-trips the orchestrator requests", () => {
    const reqs: Request[] = [
      { op: "set_orchestrator", id: "a", on: true, instructions: "Ask me." },
      { op: "orchestrator_text", parent: "p" },
      { op: "orchestrator_text", id: "a" },
    ];
    const res: Response = { type: "orchestrator_text", fixed: "F", prefilled: "P" };
    expect(JSON.parse(JSON.stringify([reqs, res]))).toEqual([reqs, res]);
  });
});

describe("normalizeBrief", () => {
  it("fills what the service leaves out", () => {
    expect(normalizeBrief({ session: "a" })).toEqual({
      session: "a",
      issue: null,
      suggestion: null,
      name: null,
      about: null,
      done: [],
      next: [],
      report: null,
      so_far: [],
      questions: [],
      writing: false,
      failed: false,
      not_picked_up: false,
      written_at: null,
      written_by: null,
    });
  });
  it("keeps what is there", () => {
    const b = normalizeBrief({ session: "a", name: "N", done: ["x"], writing: true, written_by: "claude", written_at: 5 });
    expect([b.name, b.done, b.writing, b.written_by, b.written_at]).toEqual(["N", ["x"], true, "claude", 5]);
  });
});

describe("v10 shapes", () => {
  it("round-trips", () => {
    const reqs: Request[] = [
      { op: "set_parent", id: "a", parent: "p" },
      { op: "set_parent", id: "a", parent: null },
    ];
    expect(JSON.parse(JSON.stringify(reqs))).toEqual(reqs);
  });
});

describe("v13 shapes", () => {
  it("round-trips the questions", () => {
    const reqs: Request[] = [
      { op: "ask_user", by: "a", text: "Which?" },
      { op: "ask_user", by: "a", text: "Which?", about: "kid", anyway: true },
      { op: "close_asked", by: "a", numbers: [1, 2] },
      { op: "list_asked", by: "a" },
      { op: "dismiss_question", id: "a", number: 1 },
      { op: "dismiss_question", id: "a" },
    ];
    const res: Response = { type: "asked", number: 1, open: [{ number: 1, text: "Which?", steps: [], about: null, about_name: null, at: 2, stage: "writing", context: null }] };
    expect(JSON.parse(JSON.stringify([reqs, res]))).toEqual([reqs, res]);
  });
});
