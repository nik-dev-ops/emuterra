#!/usr/bin/env python3
"""Check measurements and binaries against the budgets in docs/budgets.md.

Usage: python ci/quality-gate.py [--require-measured] [--binary PATH] [--input DIR]
"""

from __future__ import annotations

import argparse
import json
import os
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

EXIT_OK = 0
EXIT_BUDGET = 1
EXIT_SETUP = 2
EXIT_NOT_MEASURED = 3

COLUMNS = [
    "id",
    "scope",
    "metric",
    "unit",
    "compare",
    "limit",
    "tol_pct",
    "tol_basis",
    "rule",
    "source",
    "measured",
    "measured_on",
]

TABLE_MARKER = "quality-gate:v1"

TIME_IN_NS = {"s": 1e9, "ms": 1e6, "µs": 1e3}

KNOWN_UNITS = set(TIME_IN_NS) | {"MiB", "MB", "count", "%", "MB/s"}
KNOWN_COMPARE = {"<", ">"}
KNOWN_SCOPE = {"gui", "cli", "bench"}
KNOWN_TOL_BASIS = {"baseline", "limit", "-"}
KNOWN_RULES = {"criterion", "rss", "fd", "startup", "binary", "-"}

FORBIDDEN_DEPS = ("libwgpu", "libX11")

FD_REQUIRED_CYCLES = 200

RUN_ROW_ID = re.compile(r"^cli_run_(\d+)_hosts(?:_rss)?$")

def required_hosts(row_id: str) -> int | None:
    match = RUN_ROW_ID.match(row_id)
    return int(match.group(1)) if match else None

FLOAT_EPS = 1e-9

CRITERION_BASELINE_DIRS = ("main", "base")

INPUT_KINDS = {"criterion": "criterion", "rss": "rss", "fd": "fd", "startup": "startup"}

REPO_ROOT = Path(__file__).resolve().parent.parent

PRODUCT_PROFILE = "dist"

class SetupError(Exception):
    """Setup error: exit 2. There is no point in continuing."""

@dataclass(frozen=True)
class Row:

    id: str
    scope: str
    metric: str
    unit: str
    compare: str
    limit: float
    tol_pct: float | None
    tol_basis: str
    rule: str
    source: str
    measured: float | None
    measured_on: str

    @property
    def is_tolerance_needed(self) -> bool:
        return (self.tol_pct is None) == (self.tol_basis == "-")

    def allowed_against(self, reference: float | None) -> float:
        t = 0.0 if self.tol_pct is None else self.tol_pct
        if self.tol_basis == "baseline":
            if reference is None:
                raise SetupError(
                    f"row {self.id}: tol_basis is baseline but no baseline value is available"
                )
            return reference * (1 - t / 100) if self.compare == ">" else reference * (1 + t / 100)
        factor = 1 - t / 100 if self.compare == ">" else 1 + t / 100
        return self.limit * factor

    def violated_by(self, value: float, reference: float | None) -> bool:
        allowed = self.allowed_against(reference)
        slack = FLOAT_EPS * max(abs(allowed), abs(value), 1.0)
        return value < allowed - slack if self.compare == ">" else value > allowed + slack

@dataclass
class Finding:

    rule: str
    row_id: str
    ok: bool
    measured: bool
    message: str

def _cells(line: str) -> list[str]:
    body = line.strip()
    if body.startswith("|"):
        body = body[1:]
    if body.endswith("|"):
        body = body[:-1]
    return [c.strip().strip("`") for c in body.split("|")]

def _is_separator(line: str) -> bool:
    return line.strip().startswith("|") and set(line.strip()) <= set("|-: ")

def _parse_number(text: str, where: str) -> float:
    try:
        return float(text)
    except ValueError as e:
        raise SetupError(f"{where}: {text!r} is not a number") from e

def load_budgets(path: Path) -> dict[str, Row]:
    if not path.is_file():
        raise SetupError(f"budget table not found: {path}")
    lines = path.read_text(encoding="utf-8").splitlines()

    marker_at = [i for i, l in enumerate(lines) if TABLE_MARKER in l]
    if not marker_at:
        raise SetupError(
            f"{path}: marker '<!-- {TABLE_MARKER} -->' not found; the gate will not "
            "guess which table it owns"
        )

    header_at = None
    for i in range(marker_at[0], len(lines)):
        if lines[i].strip().startswith("|") and _cells(lines[i]) == COLUMNS:
            header_at = i
            break
    if header_at is None:
        raise SetupError(
            f"{path}: no table header matching {COLUMNS} after the {TABLE_MARKER} marker"
        )
    if header_at + 1 >= len(lines) or not _is_separator(lines[header_at + 1]):
        raise SetupError(f"{path}:{header_at + 2}: header is not followed by a separator row")

    rows: dict[str, Row] = {}
    line_no = header_at + 2
    for raw in lines[header_at + 2 :]:
        if not raw.strip().startswith("|"):
            break
        line_no += 1
        cells = _cells(raw)
        where = f"{path}:{line_no}"
        if len(cells) != len(COLUMNS):
            raise SetupError(
                f"{where}: {len(cells)} cells, expected {len(COLUMNS)} "
                "(a cell containing '|' is not supported and must be rewritten)"
            )
        rec = dict(zip(COLUMNS, cells))

        rid = rec["id"]
        if not rid or rid == "-":
            raise SetupError(f"{where}: empty id")
        if rid in rows:
            raise SetupError(f"{where}: duplicate id {rid!r} (first seen above)")
        if not rid.replace("_", "").replace("-", "").isalnum() or rid[0].isdigit():
            raise SetupError(f"{where}: id {rid!r} must be lower-case letters, digits, '_' or '-'")

        for column, allowed in (
            ("scope", KNOWN_SCOPE),
            ("unit", KNOWN_UNITS),
            ("compare", KNOWN_COMPARE),
            ("rule", KNOWN_RULES),
        ):
            if rec[column] not in allowed:
                raise SetupError(
                    f"{where}: {column}={rec[column]!r} not in {sorted(allowed)}"
                )

        tol = None if rec["tol_pct"] == "-" else _parse_number(rec["tol_pct"], where)
        if rec["tol_basis"] not in KNOWN_TOL_BASIS:
            raise SetupError(f"{where}: tol_basis={rec['tol_basis']!r} not in {sorted(KNOWN_TOL_BASIS)}")
        measured = None if rec["measured"] == "-" else _parse_number(rec["measured"], where)
        if measured is None and rec["measured_on"] != "-":
            raise SetupError(
                f"{where}: measured='-' but measured_on={rec['measured_on']!r} — a date "
                "without a value is a claim nobody observed"
            )
        if measured is not None and rec["measured_on"] == "-":
            raise SetupError(f"{where}: measured={measured} but measured_on='-'")
        if rec["measured_on"] != "-":
            parts = rec["measured_on"].split("-")
            if len(parts) != 3 or not all(p.isdigit() for p in parts):
                raise SetupError(f"{where}: measured_on={rec['measured_on']!r} is not YYYY-MM-DD")

        row = Row(
            id=rid,
            scope=rec["scope"],
            metric=rec["metric"],
            unit=rec["unit"],
            compare=rec["compare"],
            limit=_parse_number(rec["limit"], where),
            tol_pct=tol,
            tol_basis=rec["tol_basis"],
            rule=rec["rule"],
            source=rec["source"],
            measured=measured,
            measured_on=rec["measured_on"],
        )
        if not row.is_tolerance_needed:
            raise SetupError(
                f"{where}: tol_pct={rec['tol_pct']!r} and tol_basis={rec['tol_basis']!r} "
                "disagree — a tolerance needs a base to be relative to"
            )
        rows[rid] = row
    if not rows:
        raise SetupError(f"{path}: budget table after the marker has no rows")
    return rows

@dataclass
class Measurement:

    value: float
    unit: str
    baseline: float | None
    source: str
    baseline_ref: str | None = None
    cycles: int | None = None
    hosts: int | None = None

def _to_row_unit(row: Row, value: float, unit: str, source: str) -> float:
    if unit == row.unit:
        return value
    if unit in TIME_IN_NS and row.unit in TIME_IN_NS:
        return value * TIME_IN_NS[unit] / TIME_IN_NS[row.unit]
    raise SetupError(
        f"{source}: unit {unit!r} cannot be converted to the budget row unit "
        f"{row.unit!r} (row {row.id})"
    )

def read_measurement_file(path: Path, row: Row) -> Measurement:
    try:
        raw = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError) as e:
        raise SetupError(f"{path}: not readable JSON: {e}") from e
    if not isinstance(raw, dict):
        raise SetupError(f"{path}: top level must be an object")
    for key in ("id", "unit", "candidate"):
        if key not in raw:
            raise SetupError(f"{path}: missing required key {key!r}")
    if raw["id"] != row.id:
        raise SetupError(f"{path}: id={raw['id']!r} but the file is the input for {row.id!r}")
    if raw["unit"] not in KNOWN_UNITS:
        raise SetupError(f"{path}: unit={raw['unit']!r} not in {sorted(KNOWN_UNITS)}")
    if not isinstance(raw["candidate"], (int, float)):
        raise SetupError(f"{path}: candidate must be a number")

    baseline = raw.get("baseline")
    if baseline is not None and not isinstance(baseline, (int, float)):
        raise SetupError(f"{path}: baseline must be a number or null")
    cycles = raw.get("cycles")
    if cycles is not None and not isinstance(cycles, int):
        raise SetupError(f"{path}: cycles must be an integer or absent")
    hosts = raw.get("hosts")
    if hosts is not None and not isinstance(hosts, int):
        raise SetupError(f"{path}: hosts must be an integer or absent")
    return Measurement(
        value=_to_row_unit(row, float(raw["candidate"]), str(raw["unit"]), str(path)),
        unit=str(raw["unit"]),
        baseline=None
        if baseline is None
        else _to_row_unit(row, float(baseline), str(raw["unit"]), str(path)),
        source=str(path),
        baseline_ref=raw.get("baseline_ref"),
        cycles=cycles,
        hosts=hosts,
    )

def read_criterion_dir(root: Path) -> dict[str, tuple[float, float]]:
    if not root.is_dir():
        raise SetupError(f"criterion directory not found: {root}")
    found: dict[str, tuple[float, float]] = {}
    for estimates in sorted(root.rglob("new/estimates.json")):
        bench_dir = estimates.parent.parent
        bench = bench_dir.name
        if bench in found:
            raise SetupError(
                f"{root}: benchmark {bench!r} appears more than once under criterion; "
                "two different groups with the same name would compare the wrong pair"
            )
        baseline = None
        for name in CRITERION_BASELINE_DIRS:
            candidate = bench_dir / name / "estimates.json"
            if candidate.is_file():
                baseline = candidate
                break
        if baseline is None:
            continue
        try:
            found[bench] = (_criterion_mean(baseline), _criterion_mean(estimates))
        except (OSError, json.JSONDecodeError, KeyError, TypeError) as e:
            raise SetupError(f"{estimates}: not a criterion estimates.json: {e}") from e
    return found

def _criterion_mean(path: Path) -> float:
    data = json.loads(path.read_text(encoding="utf-8"))
    return float(data["mean"]["point_estimate"])

def _fmt(value: float, unit: str) -> str:
    text = f"{value:.2f}".rstrip("0").rstrip(".")
    return f"{text} {unit}"

def _pct(actual: float, reference: float) -> float:
    if reference == 0:
        return float("inf")
    return (actual - reference) / reference * 100

def _emit(rule: str, row_id: str, ok: bool, measured: bool, message: str) -> Finding:
    if not measured:
        print(f"NOT MEASURED  {rule:<10} {row_id}: {message}")
    elif ok:
        print(f"PASS          {rule:<10} {row_id}: {message}")
    else:
        print(f"FAIL          {rule:<10} {row_id}: {message}")
        print(f"::error title={row_id}::{message}")
    return Finding(rule, row_id, ok, measured, message)

def _optional_finding(rule: str, row: Row, reason: str) -> Finding:
    return _emit(rule, row.id, ok=True, measured=False, message=reason)

def _hosts_check(rule: str, row: Row, m: Measurement) -> Finding | None:
    needed = required_hosts(row.id)
    if needed is None:
        return None
    if m.hosts is None:
        return _optional_finding(
            rule,
            row,
            f"the measurement {m.source} does not say how many hosts the run was over; "
            f"the row is a run over {needed}",
        )
    if m.hosts != needed:
        return _optional_finding(
            rule,
            row,
            f"the measurement {m.source} is a run over {m.hosts} hosts; the row is a run "
            f"over {needed}, and a run over another number of hosts is another measurement",
        )
    return None

def rule_criterion(rows: dict[str, Row], criterion_dir: Path | None, input_dir: Path) -> list[Finding]:
    native = read_criterion_dir(criterion_dir) if criterion_dir else {}
    findings = []
    for row in rows.values():
        if row.rule != "criterion":
            continue
        baseline = candidate = None
        unit = "ns"
        source = None
        if row.id in native and row.unit in TIME_IN_NS:
            base_ns, new_ns = native[row.id]
            factor = TIME_IN_NS[row.unit]
            baseline, candidate = base_ns / factor, new_ns / factor
            source = f"{criterion_dir}/{row.id}"
        else:
            path = input_dir / "criterion" / f"{row.id}.json"
            if path.is_file():
                m = read_measurement_file(path, row)
                candidate, baseline, unit, source = m.value, m.baseline, m.unit, m.source
            elif row.id in native:
                findings.append(
                    _optional_finding(
                        "criterion",
                        row,
                        f"criterion measures time in ns; unit {row.unit!r} needs another source",
                    )
                )
                continue
        if candidate is None:
            findings.append(
                _optional_finding(
                    "criterion",
                    row,
                    f"no baseline for {row.id} (looked in {criterion_dir or '<none>'} and "
                    f"{input_dir / 'criterion' / (row.id + '.json')})",
                )
            )
            continue
        if baseline is None:
            findings.append(
                _optional_finding(
                    "criterion", row, "measurement has no baseline value; regression needs one"
                )
            )
            continue

        allowed = row.allowed_against(baseline)
        if not row.violated_by(candidate, baseline):
            findings.append(
                _emit(
                    "criterion",
                    row.id,
                    ok=True,
                    measured=True,
                    message=(
                        f"{_fmt(baseline, row.unit)} baseline -> {_fmt(candidate, row.unit)} "
                        f"({_pct(candidate, baseline):+.1f}%, budget max +{row.tol_pct:.0f}%)"
                    ),
                )
            )
        else:
            findings.append(
                _emit(
                    "criterion",
                    row.id,
                    ok=False,
                    measured=True,
                    message=(
                        f"performance regressed: {_fmt(baseline, row.unit)} baseline -> "
                        f"{_fmt(candidate, row.unit)} candidate "
                        f"({_pct(candidate, baseline):+.1f}%, budget max +{row.tol_pct:.0f}%); "
                        f"regressed more than {row.tol_pct:.0f} % vs baseline "
                        f"(ceiling {_fmt(allowed, row.unit)}); source {source}"
                    ),
                )
            )
    return findings

def rule_rss(rows: dict[str, Row], input_dir: Path) -> list[Finding]:
    findings = []
    for row in rows.values():
        if row.rule != "rss":
            continue
        path = input_dir / "rss" / f"{row.id}.json"
        if not path.is_file():
            findings.append(_optional_finding("rss", row, f"no measurement at {path}"))
            continue
        m = read_measurement_file(path, row)
        refused = _hosts_check("rss", row, m)
        if refused is not None:
            findings.append(refused)
            continue
        allowed = row.allowed_against(None)
        base_txt = f"{_fmt(m.baseline, row.unit)} baseline -> " if m.baseline is not None else ""
        if m.value > allowed:
            findings.append(
                _emit(
                    "rss",
                    row.id,
                    ok=False,
                    measured=True,
                    message=(
                        f"RSS over budget: {base_txt}{_fmt(m.value, row.unit)} candidate; "
                        f"limit {_fmt(row.limit, row.unit)} ({row.source}), allowed "
                        f"{_fmt(allowed, row.unit)} (+{row.tol_pct:.0f} %); source {m.source}"
                    ),
                )
            )
        else:
            findings.append(
                _emit(
                    "rss",
                    row.id,
                    ok=True,
                    measured=True,
                    message=f"{base_txt}{_fmt(m.value, row.unit)} candidate, limit "
                    f"{_fmt(allowed, row.unit)} ({row.source})",
                )
            )
    return findings

def rule_fd(rows: dict[str, Row], input_dir: Path) -> list[Finding]:
    fd_rows = [r for r in rows.values() if r.rule == "fd"]
    inputs = sorted((input_dir / "fd").glob("*.json")) if (input_dir / "fd").is_dir() else []
    by_id = {r.id: r for r in fd_rows}
    primary = next(
        (read_measurement_file(p, by_id[p.stem]) for p in inputs if p.stem in by_id), None
    )
    if primary is None:
        reason = (
            f"no open/close measurement in {input_dir / 'fd'} "
            f"(scenario ids: {', '.join(sorted(by_id)) or 'none'})"
        )
        return [_optional_finding("fd", r, reason) for r in fd_rows]

    before = primary.baseline if primary.baseline is not None else 0.0
    delta = primary.value - before
    cycles = primary.cycles
    cycle_txt = f"over {cycles} cycles, " if cycles else ""
    band = (
        f"min {min(r.limit for r in fd_rows):.0f}, max {max(r.limit for r in fd_rows):.0f}"
    )
    findings = []
    for row in fd_rows:
        if cycles is not None and cycles < FD_REQUIRED_CYCLES:
            findings.append(
                _optional_finding(
                    "fd",
                    row,
                    f"measurement ran {cycles} cycles, {row.source} requires "
                    f"{FD_REQUIRED_CYCLES}; a shorter loop cannot show a per-cycle leak",
                )
            )
            continue
        if row.violated_by(delta, None):
            findings.append(
                _emit(
                    "fd",
                    row.id,
                    ok=False,
                    measured=True,
                    message=(
                        f"fd/handle leak: {cycle_txt}{_fmt(before, 'count')} before -> "
                        f"{_fmt(primary.value, 'count')} after, delta {delta:+.0f} "
                        f"{row.unit}; budget is [{band}] {row.unit} ({row.source}); "
                        f"source {primary.source}"
                    ),
                )
            )
        else:
            findings.append(
                _emit(
                    "fd",
                    row.id,
                    ok=True,
                    measured=True,
                    message=(
                        f"{cycle_txt}{_fmt(before, 'count')} before -> "
                        f"{_fmt(primary.value, 'count')} after, delta {delta:+.0f} "
                        f"{row.unit}; budget is [{band}] {row.unit}"
                    ),
                )
            )
    return findings

def rule_startup(rows: dict[str, Row], input_dir: Path) -> list[Finding]:
    findings = []
    for row in rows.values():
        if row.rule != "startup":
            continue
        path = input_dir / "startup" / f"{row.id}.json"
        if not path.is_file():
            findings.append(_optional_finding("startup", row, f"no measurement at {path}"))
            continue
        m = read_measurement_file(path, row)
        refused = _hosts_check("startup", row, m)
        if refused is not None:
            findings.append(refused)
            continue
        if m.baseline is None:
            findings.append(
                _optional_finding("startup", row, f"measurement {m.source} has no baseline")
            )
            continue
        allowed = row.allowed_against(m.baseline)
        if m.value > allowed:
            findings.append(
                _emit(
                    "startup",
                    row.id,
                    ok=False,
                    measured=True,
                    message=(
                        f"startup {_pct(m.value, m.baseline):+.1f} % slower than baseline: "
                        f"{_fmt(m.baseline, row.unit)} -> {_fmt(m.value, row.unit)} "
                        f"(budget max +{row.tol_pct:.0f}%, max {_fmt(allowed, row.unit)}); "
                        f"baseline {m.baseline_ref or 'unstated'}; source {m.source}"
                    ),
                )
            )
        else:
            findings.append(
                _emit(
                    "startup",
                    row.id,
                    ok=True,
                    measured=True,
                    message=f"{_fmt(m.baseline, row.unit)} -> {_fmt(m.value, row.unit)} "
                    f"({_pct(m.value, m.baseline):+.1f} %, budget max +{row.tol_pct:.0f} %)",
                )
            )
    return findings

def validate_input_tree(input_dir: Path, rows: dict[str, Row]) -> None:
    if not input_dir.is_dir():
        return
    for kind in INPUT_KINDS:
        directory = input_dir / kind
        if not directory.is_dir():
            continue
        for path in sorted(directory.glob("*.json")):
            row = rows.get(path.stem)
            if row is None:
                raise SetupError(
                    f"{path}: no row with id {path.stem!r} in the budget table; an input "
                    "that names no budget is a setup error, not a skipped measurement"
                )
            if row.rule != kind:
                raise SetupError(
                    f"{path}: id {row.id!r} has rule={row.rule!r} but the file sits in "
                    f"{kind}/; the gate would never read it"
                )

def _run(cmd: list[str]) -> subprocess.CompletedProcess:
    try:
        return subprocess.run(cmd, capture_output=True, text=True, timeout=120)
    except (OSError, subprocess.SubprocessError) as e:
        return subprocess.CompletedProcess(cmd, returncode=127, stdout="", stderr=str(e))

def linked_libraries(binary: Path) -> tuple[list[str], str]:
    system = os.name
    if system == "nt":
        for tool, args in (
            ("dumpbin", ["/DEPENDENTS"]),
            ("llvm-objdump", ["-p"]),
            ("objdump", ["-p"]),
        ):
            if _which(tool) is None:
                continue
            proc = _run([tool, *args, str(binary)])
            if proc.returncode != 0:
                continue
            names = []
            for line in proc.stdout.splitlines():
                stripped = line.strip()
                if stripped.lower().startswith("dll name:"):
                    names.append(stripped.split(":", 1)[1].strip())
                elif stripped.endswith(".dll"):
                    names.append(stripped)
            return names, f"{tool} {' '.join(args)}"
        raise SetupError(
            f"{binary}: no dependency reader available (need dumpbin, llvm-objdump or objdump)"
        )

    if system == "Darwin":
        if _which("otool") is None:
            raise SetupError(f"{binary}: otool not available for macOS dependency reading")
        proc = _run(["otool", "-L", str(binary)])
        if proc.returncode != 0:
            raise SetupError(f"{binary}: otool -L failed: {proc.stderr.strip()}")
        return (
            [l.split(" (")[0].strip() for l in proc.stdout.splitlines()[1:] if l.strip()],
            "otool -L",
        )

    if _which("ldd") is not None:
        proc = _run(["ldd", str(binary)])
        if proc.returncode == 0:
            names = []
            for line in proc.stdout.splitlines():
                line = line.strip()
                if "=>" in line:
                    names.append(line.split("=>", 1)[0].strip())
                elif line and "(" in line:
                    names.append(line.split()[0])
            return names, "ldd"
    blob = binary.read_bytes()
    names = sorted({needle.decode() for needle in FORBIDDEN_DEPS if needle.encode() in blob})
    return names, "raw binary scan (ldd reported no dynamic section)"

def _which(tool: str) -> str | None:
    from shutil import which

    return which(tool)

def rule_binary(rows: dict[str, Row], binary: Path) -> list[Finding]:
    if not binary.is_file():
        raise SetupError(
            f"CLI product binary not found: {binary}. Rule 5 is a required measurement: "
            f"build it first (`cargo build --profile {PRODUCT_PROFILE} -p emuterra-cli`) "
            "or pass --binary"
        )
    size_row = rows.get("cli_binary_size")
    deps_row = rows.get("cli_binary_gui_deps")
    if size_row is None or deps_row is None:
        raise SetupError(
            "docs/budgets.md must have a `cli_binary_size` and a `cli_binary_gui_deps` row "
            "with rule=binary for rule 5 to check anything"
        )

    findings = []
    size_mib = binary.stat().st_size / (1024 * 1024)
    allowed = size_row.allowed_against(None)
    if size_mib > allowed:
        findings.append(
            _emit(
                "binary",
                size_row.id,
                ok=False,
                measured=True,
                message=(
                    f"CLI binary is {size_mib:.2f} MiB "
                    f"({binary.stat().st_size} B), limit {_fmt(size_row.limit, size_row.unit)} "
                    f"({size_row.source}); source {binary}"
                ),
            )
        )
    else:
        findings.append(
            _emit(
                "binary",
                size_row.id,
                ok=True,
                measured=True,
                message=f"CLI binary is {size_mib:.2f} MiB, limit {_fmt(allowed, size_row.unit)} "
                f"({binary.stat().st_size} B, {binary})",
            )
        )

    libraries, how = linked_libraries(binary)
    present = sorted({f for f in libraries for needle in FORBIDDEN_DEPS if f.startswith(needle)})
    if how.startswith("raw"):
        found = sorted({n for n in present if n in FORBIDDEN_DEPS})
    else:
        found = present
    if found:
        findings.append(
            _emit(
                "binary",
                deps_row.id,
                ok=False,
                measured=True,
                message=(
                    f"CLI binary links {len(found)} forbidden GUI librar"
                    f"{'y' if len(found) == 1 else 'ies'}: {', '.join(found)}; limit "
                    f"{_fmt(deps_row.limit, deps_row.unit)}; all linked ({how}): "
                    f"{', '.join(libraries) or 'none'}; source {binary}"
                ),
            )
        )
    else:
        findings.append(
            _emit(
                "binary",
                deps_row.id,
                ok=True,
                measured=True,
                message=f"no {' / '.join(FORBIDDEN_DEPS)} in CLI binary; linked via {how}: "
                f"{', '.join(libraries) or 'none'}; source {binary}",
            )
        )
    return findings

def default_binary() -> Path:
    name = "emt.exe" if os.name == "nt" else "emt"
    env = os.environ.get("EMUTERRA_CLI_BIN")
    if env:
        return Path(env)
    return REPO_ROOT / "target" / PRODUCT_PROFILE / name

def parse_args(argv: list[str]) -> argparse.Namespace:
    p = argparse.ArgumentParser(
        prog="quality-gate.py",
        description="Performance and memory budget check.",
        epilog=(
            "Exit codes: 0 all measured rows within budget, 1 a measured row is out of "
            "budget, 2 setup error, 3 a row of rules 1-4 has no input — the gate's own "
            "default, unless the advisory --allow-unmeasured is named."
        ),
    )
    p.add_argument(
        "--budgets",
        type=Path,
        default=REPO_ROOT / "docs" / "budgets.md",
        help="budget table to read (default: docs/budgets.md)",
    )
    p.add_argument(
        "--input",
        type=Path,
        default=Path(os.environ.get("EMUTERRA_GATE_INPUT", REPO_ROOT / "ci" / "measurements")),
        help="root of the normalized measurement tree (default: ci/measurements)",
    )
    p.add_argument(
        "--criterion",
        type=Path,
        default=Path(os.environ["EMUTERRA_GATE_CRITERION"])
        if os.environ.get("EMUTERRA_GATE_CRITERION")
        else None,
        help="native criterion directory (target/criterion) for rule 1",
    )
    p.add_argument(
        "--binary",
        type=Path,
        default=default_binary(),
        help="CLI product binary for rule 5 (default: target/dist/emt)",
    )
    p.add_argument(
        "--require-measured",
        action="store_true",
        help="the old spelling of the gate's own default: a row of rules 1-4 with "
        "no input is exit 3 (kept so the nightly and the push gate keep naming it)",
    )
    p.add_argument(
        "--allow-unmeasured",
        action="store_true",
        help="the advisory answer, and only an advisory one: a row of rules 1-4 "
        "with no input stays a NOT MEASURED warning instead of the default "
        "failure (exit 3); --require-measured wins over it when both are named",
    )
    p.add_argument(
        "--skip",
        action="append",
        default=[],
        choices=["criterion", "rss", "fd", "startup", "binary"],
        help="skip a rule entirely (diagnostics only; a skipped rule is not a passed rule)",
    )
    return p.parse_args(argv)

def main(argv: list[str]) -> int:
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):
            stream.reconfigure(encoding="utf-8", errors="replace")
    args = parse_args(argv)
    enforce = args.require_measured or not args.allow_unmeasured
    try:
        rows = load_budgets(args.budgets)
        validate_input_tree(args.input, rows)
        findings: list[Finding] = []
        if "criterion" not in args.skip:
            findings += rule_criterion(rows, args.criterion, args.input)
        if "rss" not in args.skip:
            findings += rule_rss(rows, args.input)
        if "fd" not in args.skip:
            findings += rule_fd(rows, args.input)
        if "startup" not in args.skip:
            findings += rule_startup(rows, args.input)
        if "binary" not in args.skip:
            findings += rule_binary(rows, args.binary)
    except SetupError as e:
        print(f"SETUP ERROR: {e}", file=sys.stderr)
        return EXIT_SETUP

    failed = [f for f in findings if not f.ok]
    unmeasured = [f for f in findings if not f.measured]
    skipped = args.skip or []
    print(
        f"\n{len(findings) - len(failed) - len(unmeasured)} passed, {len(failed)} failed, "
        f"{len(unmeasured)} not measured"
        + (f", rules skipped: {', '.join(skipped)}" if skipped else "")
    )
    if failed:
        print("\nfailed rows:")
        for f in failed:
            print(f"  - {f.rule}/{f.row_id}: {f.message}")
        return EXIT_BUDGET
    if unmeasured and enforce:
        print(
            "\na performance row has no input, and the gate treats that as a failure "
            "(a red row must never pass by omitting its input; an advisory "
            "run says --allow-unmeasured):"
        )
        for f in unmeasured:
            print(f"  - {f.rule}/{f.row_id}: {f.message}")
        return EXIT_NOT_MEASURED
    if unmeasured:
        print(
            "\nnot measured rows are warnings here **because this run said "
            "--allow-unmeasured** (the gate's own default is a failure; "
            "see docs/budgets.md for what each exit code means)"
        )
    return EXIT_OK

if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
