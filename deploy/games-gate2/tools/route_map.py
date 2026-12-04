#!/usr/bin/env python3
"""Compile a Caddyfile artefact's route order into a method+path -> upstream table.

Usage: route_map.py <adapt.json> [<other-adapt.json>]

With one file it prints the order and the map. With two it prints a before/after table showing
exactly which paths move, which is the static evidence for R13 and R14: "no path claimed twice"
and "the paths that must not move" cannot be shown without a live router, and this is the
substitute.

`subroute` handlers are descended into — a site block's handlers are wrapped, and reporting
"subroute" instead of the upstream it contains would be a table with no information in it.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

HOST = "api.ultranetwork.cc"

PROBES = [
    ("GET", "/api/records/status"),
    ("GET", "/api/games/g"),
    ("GET", "/api/games/g/abc"),
    ("POST", "/api/games/g"),
    ("POST", "/api/games/g/abc/results"),
    ("GET", "/api/games/g/abc/proof/2026-12-04"),
    ("POST", "/api/games/g/abc/rotate-key"),
    ("GET", "/api/games/registry/days/2026-12-04"),
    ("POST", "/api/records"),
    ("GET", "/api/records/days/2026-12-04"),
    ("GET", "/api/records/v1"),
    ("GET", "/api/records/v1/status"),
    ("GET", "/api/records/v1/chains/2/days"),
    ("POST", "/api/apps"),
    ("GET", "/api/apps/abc"),
    ("POST", "/api/apps/abc/rotate-key"),
    ("GET", "/api/apps/abc/proof/2026-12-04"),
    # near misses
    ("GET", "/api/recordsXYZ"),
    ("GET", "/api/appsXYZ"),
    ("GET", "/api/games/registryXYZ"),
    ("GET", "/api/games/gXYZ"),
    # Games paths that must not move
    ("GET", "/api/games/status"),
    ("GET", "/api/games/explore"),
    ("GET", "/api/games/grid/day"),
    ("GET", "/api/games/grid/answers"),
    ("POST", "/api/games/events"),
    ("POST", "/api/games/verifiers"),
    # never routed
    ("GET", "/internal/v1/anchor"),
    ("POST", "/internal/v1/anchor"),
    # the node's own
    ("GET", "/api/validate"),
    ("GET", "/"),
]


def matches(pattern: str, path: str) -> bool:
    return path.startswith(pattern[:-1]) if pattern.endswith("*") else path == pattern


def claims(route: dict, method: str, path: str) -> bool:
    for spec in route.get("match", [{}]):
        if spec.get("path") and not any(matches(p, path) for p in spec["path"]):
            return False
        for negated in spec.get("not", []):
            if negated.get("path") and any(matches(p, path) for p in negated["path"]):
                return False
        if spec.get("method") and method not in spec["method"]:
            return False
    return True


def describe_handlers(handlers: list[dict]) -> str:
    """The handler that decides the destination, not the first handler in the list.

    A route that caps the body and then proxies contains `request_body` before the proxy; naming
    the cap would produce a table that says nothing about where the request goes.
    """
    for handler in handlers:
        kind = handler.get("handler")
        if kind == "reverse_proxy":
            return "reverse_proxy " + handler.get("upstreams", [{}])[0].get("dial", "?")
        if kind == "static_response":
            return "respond " + str(handler.get("status_code", "?"))
        if kind == "subroute":
            return describe_handlers(handler["routes"][0]["handle"])
    return (handlers[0].get("handler") if handlers else "?") or "?"


def describe(route: dict) -> str:
    return describe_handlers(route["handle"])


def matcher_text(route: dict) -> str:
    spec = (route.get("match") or [{}])[0]
    if not spec:
        return "(catch-all, no matcher)"
    parts = []
    if spec.get("path"):
        parts.append("path " + " ".join(spec["path"]))
    for negated in spec.get("not", []):
        if negated.get("path"):
            parts.append("NOT path " + " ".join(negated["path"]))
    if spec.get("method"):
        parts.append("method " + " ".join(spec["method"]))
    return " ; ".join(parts)


def load(path: Path) -> list[dict]:
    doc = json.loads(path.read_text(encoding="utf-8"))
    for server in doc["apps"]["http"]["servers"].values():
        for route in server["routes"]:
            for spec in route.get("match", []):
                if HOST in spec.get("host", []):
                    return route["handle"][0]["routes"]
    sys.exit(f"FAIL: no server claims {HOST}")


def resolve(routes: list[dict], method: str, path: str) -> str:
    for route in routes:
        if claims(route, method, path):
            return describe(route)
    return "NO ROUTE MATCHED"


def main() -> None:
    after_path = Path(sys.argv[1])
    before_path = Path(sys.argv[2]) if len(sys.argv) > 2 else None

    after = load(after_path)
    print(f"{after_path.name}: compiled order ({len(after)} routes)")
    for i, route in enumerate(after, start=1):
        print(f"  {i}. {describe(route):<30} {matcher_text(route)}")

    if before_path is None:
        print()
        for method, path in PROBES:
            print(f"  {method:<5}{path:<40} -> {resolve(after, method, path)}")
        return

    before = load(before_path)
    print(f"\n{before_path.name}: compiled order ({len(before)} routes)")
    for i, route in enumerate(before, start=1):
        print(f"  {i}. {describe(route):<30} {matcher_text(route)}")

    print(f"\n  {chr(109)+chr(101)+chr(116)+chr(104)+chr(111)+chr(100):<6}{chr(112)+chr(97)+chr(116)+chr(104):<40} {chr(98)+chr(101)+chr(102)+chr(111)+chr(114)+chr(101):<30} after")
    moved = 0
    for method, path in PROBES:
        was = resolve(before, method, path)
        now = resolve(after, method, path)
        flag = "  " if was == now else "→ "
        if was != now:
            moved += 1
        print(f"{flag}{method:<6}{path:<40} {was:<30} {now}")

    print(f"\npaths whose handler changes: {moved}")
    dead = [i for i, r in enumerate(after, start=1)
            if not any(claims(r, m, p) for m, p in PROBES)]
    print(f"routes not exercised by this probe set: {dead or 'none'}")


if __name__ == "__main__":
    main()
