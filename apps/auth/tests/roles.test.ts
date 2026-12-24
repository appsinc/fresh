/**
 * The four roles as a capability matrix (D-043).
 *
 * Every role is checked against every statement, because the authorization
 * matrix is the thing `apps/api` will later be handed, and a permission that
 * silently widens fails open.
 */

import { describe, expect, it } from "vitest";
import { INVITABLE_BY_EDITOR, roles, statement } from "../src/roles";
import { isSeat } from "../src/seats";

const can = (role: keyof typeof roles, resource: keyof typeof statement, action: string) =>
  roles[role].authorize({ [resource]: [action] } as never).success;

describe("owner", () => {
  it("can do everything, including billing and deleting the workspace", () => {
    expect(can("owner", "workspace", "delete")).toBe(true);
    expect(can("owner", "billing", "manage")).toBe(true);
    expect(can("owner", "member", "remove")).toBe(true);
    expect(can("owner", "file", "delete")).toBe(true);
  });
});

describe("can edit", () => {
  it("creates and changes files", () => {
    expect(can("admin", "file", "create")).toBe(true);
    expect(can("admin", "file", "update")).toBe(true);
    expect(can("admin", "file", "delete")).toBe(true);
  });

  it("cannot delete the workspace or manage billing", () => {
    expect(can("admin", "workspace", "delete")).toBe(false);
    expect(can("admin", "billing", "manage")).toBe(false);
  });

  it("may invite, but only people who are not seats", () => {
    expect(can("admin", "member", "invite")).toBe(true);
    // An editor who can add editors can raise the bill without the owner —
    // who is the one paying — ever seeing it.
    for (const role of INVITABLE_BY_EDITOR) expect(isSeat(role)).toBe(false);
    expect(INVITABLE_BY_EDITOR).not.toContain("admin");
    expect(INVITABLE_BY_EDITOR).not.toContain("owner");
  });
});

describe("can comment", () => {
  it("reads and comments, and writes no files", () => {
    expect(can("member", "comment", "create")).toBe(true);
    expect(can("member", "file", "read")).toBe(true);
    expect(can("member", "file", "update")).toBe(false);
    expect(can("member", "file", "create")).toBe(false);
  });

  it("is free (D-047)", () => {
    expect(isSeat("member")).toBe(false);
  });
});

describe("can view", () => {
  it("reads only", () => {
    expect(can("viewer", "file", "read")).toBe(true);
    expect(can("viewer", "comment", "read")).toBe(true);
    expect(can("viewer", "comment", "create")).toBe(false);
    expect(can("viewer", "file", "update")).toBe(false);
    expect(can("viewer", "member", "invite")).toBe(false);
  });

  it("is free (D-047)", () => {
    expect(isSeat("viewer")).toBe(false);
  });
});

describe("export", () => {
  it("is available to every role, including the free ones", () => {
    // Pairs with the plan-state rule: export is never gated by money either
    // (D-050). Both halves have to hold for the promise to be real.
    for (const role of ["owner", "admin", "member", "viewer"] as const) {
      expect(can(role, "file", "export"), `${role} must be able to export`).toBe(true);
    }
  });
});
