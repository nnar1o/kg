#!/usr/bin/env python3
"""CLI for the paired agent-effectiveness benchmark.

Offline (default, deterministic, no provider cost):
  python3 run.py --manifest cases/manifest.json --mock \
      --model fake/model --out out/local
Live (explicit, operator pays provider cost; never run by CI):
  python3 run.py --manifest cases/manifest.json --live \
      --agent-command-json '["python3","/abs/opencode_adapter.py"]' \
      --kg-binary /abs/kg-mcp --model provider/model \
      --repeats 3 --timeout-seconds 600 --out out/live-local
Dry run validates manifests/hashes and prints the plan/unknown cost:
  python3 run.py --manifest cases/manifest.json --dry-run --mock
"""
import argparse
import json
import os
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import harness  # noqa: E402


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--manifest", required=True)
    ap.add_argument("--agent-command-json", default=None,
                    help="JSON array argv for the external adapter")
    ap.add_argument("--mock", action="store_true",
                    help="use the offline fake adapter (not live evidence)")
    ap.add_argument("--live", action="store_true",
                    help="explicit live run (operator-initiated, paid)")
    ap.add_argument("--kg-binary", default=None)
    ap.add_argument("--baseline-kg-binary", default=None)
    ap.add_argument("--model", default="fake/model")
    ap.add_argument("--repeats", type=int, default=1)
    ap.add_argument("--out", default="out/local")
    ap.add_argument("--timeout-seconds", type=int, default=60)
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--dry-run", action="store_true")
    args = ap.parse_args(argv)
    here = os.path.dirname(os.path.abspath(__file__))
    if args.mock and args.agent_command_json:
        ap.error("--mock and --agent-command-json are mutually exclusive")
    if args.mock and args.live:
        ap.error("--mock cannot be combined with --live")
    agent_command = None
    if args.mock:
        agent_command = [sys.executable, os.path.join(here, "mock_adapter.py")]
    elif args.agent_command_json:
        try:
            agent_command = json.loads(args.agent_command_json)
        except ValueError as exc:
            ap.error("--agent-command-json is not valid JSON: %s" % exc)
    if args.dry_run:
        cases = harness.load_manifest(args.manifest)
        plan = {"live_status": "NOT_RUN" if not args.live
                else "LIVE_NOT_PROVEN (requires completed live runs)",
                "cost": "unknown (provider cost depends on actual usage; "
                        "no usage is estimated)",
                "repeats": args.repeats, "seed": args.seed,
                "timeout_seconds": args.timeout_seconds,
                "arms": ["kg", "nokg"] +
                        (["baseline"] if args.baseline_kg_binary else []),
                "cases": [{"id": c["meta"]["id"],
                           "category": c["meta"]["category"],
                           "phases": c["meta"].get("phases", 1),
                           "sha256": c["sha256"]} for c in cases]}
        print(json.dumps(plan, indent=2, sort_keys=True))
        return 0
    if not agent_command:
        ap.error("provide --mock or --agent-command-json "
                 "(or --dry-run)")
    harness.run_benchmark(
        args.manifest, agent_command=agent_command, model=args.model,
        repeats=args.repeats, out_dir=args.out,
        timeout_seconds=args.timeout_seconds, seed=args.seed,
        kg_binary=args.kg_binary,
        baseline_kg_binary=args.baseline_kg_binary,
        live=bool(args.live))
    summary_path = os.path.join(args.out, "summary.json")
    with open(summary_path) as fh:
        summary = json.load(fh)
    print("live_status=%s attempted=%d paired=%d incomplete=%d" % (
        summary["live_status"], summary["attempted_runs"],
        summary["pair_count"], summary["incomplete_pairs"]))
    print("report: %s" % os.path.join(args.out, "report.md"))
    return 0


if __name__ == "__main__":
    sys.exit(main())
