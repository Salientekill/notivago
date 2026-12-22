import { expect, test } from "vitest";
import type { PortEntry } from "./api";
import { filterGroups, groupPorts } from "./ports";

const port = (port: number, pid: number, name: string, isProtected = false): PortEntry => ({
  port,
  pid,
  name,
  start_time: pid * 10,
  protected: isProtected,
});

test("groups the ports of each process, in port order", () => {
  const groups = groupPorts([port(5555, 7, "qemu.exe"), port(3000, 9, "node.exe"), port(5554, 7, "qemu.exe")]);
  expect(groups.map((g) => [g.name, g.pid, g.ports])).toEqual([
    ["node.exe", 9, [3000]],
    ["qemu.exe", 7, [5554, 5555]],
  ]);
});
test("processes with the same name stay apart", () => {
  expect(groupPorts([port(3000, 1, "node.exe"), port(3001, 2, "node.exe")])).toHaveLength(2);
});
test("one protected entry protects the whole process", () => {
  expect(groupPorts([port(1, 4, "x"), port(2, 4, "x", true)])[0].protected).toBe(true);
});
test("filters by name or port", () => {
  const groups = groupPorts([port(5554, 7, "qemu.exe"), port(3000, 9, "Node.exe")]);
  expect(filterGroups(groups, " node ").map((g) => g.pid)).toEqual([9]);
  expect(filterGroups(groups, ":555").map((g) => g.pid)).toEqual([7]);
  expect(filterGroups(groups, "")).toHaveLength(2);
});
