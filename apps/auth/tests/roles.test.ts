/**
 * The four roles, for the capabilities **this deployable enforces** (D-057).
 *
 * `workspace`, `member` and `billing` only. `file` and `comment` moved to
 * `crates/authz`, where `apps/api` enforces them, and are tested there —
 * including the one that used to live here, that every role may export. They
 * were declared in this file before D-057 and could never have been enforced
 * from a Worker that has no files, which is the drift the decision prevents.
 */

import { describe, expect, it } from "vitest";
import { INVITABLE_BY_EDITOR, roles, statement } from "../src/roles";
import { isSeat } from "../src/seats";

const can = (role: keyof typeof roles, resource: keyof typeof statement, action: string) =>
  roles[role].authorize({ [resource]: [action] } as never).success;

describe("the split with apps/api (D-057)", () => {
  it("declares nothing apps/api enforces", () => {
    // `cargo xtask check` fails the build on this too. Both, because the
    // guardrail catches it in CI and this catches it in the editor.
    expect(Object.keys(statement).sort()).toEqual(["billing", "member", "workspace"]);
  });
});

describe("owner", () => {
  it("can do everything, including billing and deleting the workspace", () => {
    expect(can("owner", "workspace", "delete")).toBe(true);
    expect(can("owner", "workspace", "update")).toBe(true);
    expect(can("owner", "billing", "manage")).toBe(true);
    expect(can("owner", "member", "remove")).toBe(true);
    expect(can("owner", "member", "update")).toBe(true);
  });
});

describe("can edit", () => {
  it("cannot delete the workspace or manage billing", () => {
    expect(can("admin", "workspace", "delete")).toBe(false);
    expect(can("admin", "billing", "manage")).toBe(false);
    // Seeing the bill is not the same as changing it.
    expect(can("admin", "billing", "read")).toBe(true);
  });

  it("may invite, but only people who are not seats", () => {
    expect(can("admin", "member", "invite")).toBe(true);
    expect(can("admin", "member", "remove")).toBe(false);
    // An editor who can add editors can raise the bill without the owner —
    // who is the one paying — ever seeing it.
    for (const role of INVITABLE_BY_EDITOR) expect(isSeat(role)).toBe(false);
    expect(INVITABLE_BY_EDITOR).not.toContain("admin");
    expect(INVITABLE_BY_EDITOR).not.toContain("owner");
  });
});

describe("can comment and can view", () => {
  it("administer nothing", () => {
    for (const role of ["member", "viewer"] as const) {
      expect(can(role, "workspace", "update")).toBe(false);
      expect(can(role, "member", "invite")).toBe(false);
      expect(can(role, "billing", "read")).toBe(false);
    }
  });

  it("are free (D-047)", () => {
    expect(isSeat("member")).toBe(false);
    expect(isSeat("viewer")).toBe(false);
  });
});

describe("seats", () => {
  it("are exactly the roles that administer", () => {
    // Not a coincidence worth losing: paying and editing are the same
    // boundary (D-047), so a new role is a pricing decision.
    expect(isSeat("owner")).toBe(true);
    expect(isSeat("admin")).toBe(true);
  });
});
