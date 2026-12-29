import { existsSync } from "node:fs";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { startService } from "../support/service.ts";
import { expect, test } from "../support/test.ts";

const row = (name: string) => new RegExp(`^${name} `);

test("starts with one workspace and no session", async ({ cthux }) => {
  await expect(cthux.page.locator(".ws")).toHaveCount(1);
  await expect(cthux.page.locator(".sess")).toHaveCount(0);
});

test("a real shell takes the typing", async ({ cthux }) => {
  await cthux.invoke("create_session", { name: "build", agent: "shell", cwd: "~" });
  await cthux.page.getByRole("button", { name: row("build") }).click();
  await cthux.typeInTerminal("echo $((40+2)) > ~/out\n");
  await expect.poll(() => readFile(path.join(cthux.home, "out"), "utf8").catch(() => "")).toBe("42\n");
});

test("Claude plays its part", async ({ cthux, claude }) => {
  await cthux.invoke("create_session", { name: "fix-login", agent: "claude", cwd: "~" });
  const says = (state: string) => cthux.page.getByRole("button", { name: `fix-login ${state}`, exact: true });
  const it = claude("fix-login");
  await it.works("Fix the login");
  await expect(says("working")).toBeVisible();
  await it.asks("Which color?", ["Red", "Blue"]);
  await expect(says("needs you")).toBeVisible();
  await it.stops("Done.");
  await expect(says("idle")).toBeVisible();
  await it.says("Hello");
  await says("idle").click();
  await expect(cthux.page.locator(".xterm-rows")).toContainText("Hello");
});

test("records instead of doing", async ({ cthux, claude }) => {
  await cthux.invoke("create_session", { name: "fix-login", agent: "claude", cwd: "~" });
  const it = claude("fix-login");
  await it.works("Fix the login");
  await expect(cthux.page.getByRole("button", { name: "fix-login working", exact: true })).toBeVisible();
  await cthux.focused(false);
  await it.asks("Which color?", ["Red", "Blue"]);
  await expect.poll(() => cthux.recorded().notices).toEqual([{ title: "fix-login needs you", body: "Which color?" }]);
});

test("a reload finds the sessions again", async ({ cthux }) => {
  await cthux.invoke("create_session", { name: "build", agent: "shell", cwd: "~" });
  await expect(cthux.page.getByRole("button", { name: row("build") })).toBeVisible();
  await cthux.reload();
  await expect(cthux.page.getByRole("button", { name: row("build") })).toBeVisible();
});

test.describe("inside a cthux session", () => {
  const theirs = "/tmp/cxh-not-this-one";
  const old = { ...process.env };
  test.beforeEach(() => void Object.assign(process.env, { CTHUX_HOME: theirs, CTHUX_SESSION_ID: "theirs", CTHUX_NAME: "theirs" }));
  test.afterEach(() => {
    for (const k of ["CTHUX_HOME", "CTHUX_SESSION_ID", "CTHUX_NAME"]) {
      if (old[k] === undefined) delete process.env[k];
      else process.env[k] = old[k];
    }
  });

  test("never uses the cthux it runs in", async ({ cthux }) => {
    await cthux.invoke("create_session", { name: "build", agent: "shell", cwd: "~" });
    await cthux.page.getByRole("button", { name: row("build") }).click();
    await cthux.typeInTerminal('echo "$CTHUX_HOME $CTHUX_NAME" > ~/out\n');
    await expect.poll(() => readFile(path.join(cthux.home, "out"), "utf8").catch(() => "")).toBe(`${cthux.state} build\n`);
    expect(existsSync(theirs)).toBe(false);
  });
});

test("leaves nothing behind", async () => {
  const s = await startService();
  expect([s.state, s.home].map(existsSync)).toEqual([true, true]);
  await s.close();
  expect([s.state, s.home].map(existsSync)).toEqual([false, false]);
  expect(() => process.kill(s.pid, 0)).toThrow("ESRCH");
});
