#!/usr/bin/env python3
"""Concrete OpenCode adapter for the benchmark protocol.

Verified against the installed CLI (`opencode --version` v2.5.1,
`opencode run --help`): `opencode run --format json -m <provider/model>
--auto <message>` prints JSON events on stdout and starts a fresh
session per invocation (no --continue/--session is passed). The adapter:

- never passes --thinking and drops reasoning/thinking parts, so hidden
  reasoning is neither requested nor persisted;
- takes token usage only from usage objects actually present in the
  event stream (last reported usage object), otherwise null with a
  reason -- tokens are never inferred from characters;
- reports MCP version/tools-list only if an event carries an inventory
  (otherwise the harness records it unavailable; no source revision is
  substituted for the connected binary version).

For KG arms it writes a workspace `.kg.toml` ([graphs] aliases pointing
at the runner-copied `.kg-graphs/` fixtures, instance default `project`)
and an `opencode.json` MCP entry invoking the kg-mcp binary supplied in
the request's mcp_config. The MCP config shape follows docs/mcp.md
(command = absolute kg-mcp path); live MCP wiring is exercised only by
an explicit live run, never by CI.
"""
import json
import os
import shutil
import subprocess
import sys


def _find_usage(obj, found):
    if isinstance(obj, dict):
        for key in ("tokens", "usage"):
            val = obj.get(key)
            if isinstance(val, dict) and (
                    "input" in val or "input_tokens" in val or
                    "output" in val or "output_tokens" in val):
                found.append(val)
        for val in obj.values():
            _find_usage(val, found)
    elif isinstance(obj, list):
        for val in obj:
            _find_usage(val, found)


def parse_events(lines):
    texts, tool_calls, usages, inventory = [], [], [], None
    for line in lines:
        line = line.strip()
        if not line:
            continue
        try:
            event = json.loads(line)
        except ValueError:
            continue
        _find_usage(event, usages)
        part = event.get("part") if isinstance(event, dict) else None
        if isinstance(part, dict):
            ptype = part.get("type")
            if ptype == "text" and part.get("text"):
                texts.append(part["text"])
            elif ptype == "tool":
                state = part.get("state") or {}
                inp = state.get("input") if isinstance(
                    state.get("input"), dict) else {}
                output = state.get("output")
                tool_calls.append({
                    "name": part.get("tool") or part.get("name") or "tool",
                    "status": "error" if state.get("status") in
                    ("error", "failed") else "ok",
                    "error_code": state.get("error_code"),
                    "requested_graph": inp.get("graph"),
                    "resolved_graph": inp.get("graph"),
                    "arguments": inp or None,
                    "response_bytes": len(str(output)) if output else None,
                    "returned_ids": [],
                })
        if isinstance(event, dict) and event.get("mcp_inventory"):
            inventory = event["mcp_inventory"]
    usage = None
    usage_reason = None
    if usages:
        last = usages[-1]
        cache = last.get("cache") if isinstance(
            last.get("cache"), dict) else {}
        usage = {
            "input_tokens": last.get("input", last.get("input_tokens")),
            "output_tokens": last.get("output",
                                      last.get("output_tokens")),
            "cached_input_tokens": cache.get(
                "read", last.get("cached_input_tokens")),
        }
        if usage["input_tokens"] is None and \
                usage["output_tokens"] is None:
            usage = None
    if usage is None:
        usage_reason = ("OpenCode run --format json events exposed no "
                        "token usage in this version; usage marked "
                        "missing, not inferred from characters")
    return {"status": "ok", "final_answer": "\n".join(texts),
            "usage": usage, "usage_missing_reason": usage_reason,
            "tool_calls": tool_calls, "agent_version": "opencode",
            "mcp_inventory": inventory}


def _write_workspace_configs(request, workspace):
    mcp = request.get("mcp_config") or {}
    graphs_dir = mcp.get("graphs_dir")
    if not graphs_dir:
        return
    rel = os.path.relpath(graphs_dir, workspace)
    lines = ['graph_dir = "%s"' % rel, 'default_graph = "project"', "",
             "[graphs]"]
    for name in ("project", "host", "general"):
        lines.append('%s = "%s/%s.json"' % (name, rel, name))
    with open(os.path.join(workspace, ".kg.toml"), "w") as fh:
        fh.write("\n".join(lines) + "\n")
    binary = mcp.get("kg_binary")
    if binary:
        cfg = {"mcp": {"kg": {"type": "local", "command": [binary]}}}
        with open(os.path.join(workspace, "opencode.json"), "w") as fh:
            json.dump(cfg, fh, indent=2)


def main():
    try:
        request = json.load(sys.stdin)
    except ValueError:
        request = {}
    workspace = os.getcwd()
    _write_workspace_configs(request, workspace)
    binary = os.environ.get("OPENCODE_BIN") or shutil.which("opencode") \
        or "opencode"
    argv = [binary, "run", "--format", "json", "--auto"]
    if request.get("model"):
        argv += ["-m", str(request["model"])]
    argv.append(str(request.get("prompt", "")))
    timeout = request.get("timeout_seconds") or 600
    try:
        proc = subprocess.run(argv, cwd=workspace, capture_output=True,
                              text=True, timeout=int(timeout))
    except (OSError, subprocess.TimeoutExpired) as exc:
        print(json.dumps({"status": "error",
                          "final_answer": "",
                          "error": "%s: %s" % (type(exc).__name__, exc)}))
        return 0
    result = parse_events(proc.stdout.splitlines())
    result["model"] = request.get("model")
    if proc.returncode != 0:
        result["status"] = "error"
        result["error"] = (proc.stderr or "")[-500:]
        result["final_answer"] = result["final_answer"] or ""
    print(json.dumps(result))
    return 0


if __name__ == "__main__":
    sys.exit(main())
