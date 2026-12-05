"""本次修复的状态交接辅助；保留单 bug 历史，不修改应用源码。"""
import argparse
import json
from datetime import datetime, timezone
from pathlib import Path

parser = argparse.ArgumentParser()
parser.add_argument("bug")
parser.add_argument("stage")
parser.add_argument("status", choices=["in_progress", "completed", "failed"])
parser.add_argument("--report")
parser.add_argument("--note", default="")
args = parser.parse_args()
root = Path(__file__).resolve().parent
path = root / "workflow-state.json"
state = json.loads(path.read_text())
now = datetime.now(timezone.utc).isoformat()
record = state.setdefault("bug_fixes", {}).setdefault(args.bug, {"stages": {}})
entry = record["stages"].setdefault(args.stage, {})
entry.update(status=args.status, updated_at=now)
if args.status == "in_progress":
    record["status"] = "in_progress"
    entry["started_at"] = now
else:
    entry["completed_at"] = now
    if args.status == "failed":
        record["status"] = "failed"
if args.report:
    report = root / args.report
    if args.status != "in_progress" and not report.is_file():
        raise SystemExit(f"报告未落盘：{report}")
    entry["artifact_path"] = str(report)
if args.note:
    entry["note"] = args.note
state["stages"][args.stage].update(entry)
state.update(current_stage=args.stage, current_bug=args.bug, updated_at=now)
if args.status != "in_progress":
    passed = args.status == "completed"
    suffix = ("passed" if passed else "failed") if args.stage == "CODE-REVIEW" else ("completed" if passed else "failed")
    state["last_event"] = f"{args.stage}_{suffix}"
    state["next_target"] = {"TASK-02": "developer", "TASK-03": "code-reviewer", "CODE-REVIEW": "test-engineer", "TASK-04": "main"}.get(args.stage, "main") if passed else "developer"
    if args.stage == "CODE-REVIEW":
        state["stages"][args.stage]["review_result"] = "passed" if passed else "failed"
        state["last_error"] = None if passed else (args.note or f"{args.bug} review failed")
    if args.stage == "TASK-04" and passed:
        record["status"] = "completed"
        record["completed_at"] = now
state["decisions"].append({"kind": "single_bug_stage", "bug": args.bug, "stage": args.stage, "status": args.status, "note": args.note, "at": now})
path.write_text(json.dumps(state, ensure_ascii=False, indent=2) + "\n")
mirror = root / "fix-progress.json"
if mirror.exists():
    progress = json.loads(mirror.read_text())
    progress["current_bug"] = args.bug
    for bug in progress["bugs"]:
        if bug["id"] == args.bug:
            bug["status"] = record.get("status", "in_progress")
    mirror.write_text(json.dumps(progress, ensure_ascii=False, indent=2) + "\n")
print(f"{args.bug} {args.stage}: {args.status}")
