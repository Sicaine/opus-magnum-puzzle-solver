"""Measure the Python/Rust boundary with zero search budget. Run after sourcing env.sh."""
import json
import statistics
import time

import om


def snapshot(count):
    entries = [
        dict(moves="a" + "".join("aq"[(i >> bit) & 1] for bit in range(12)),
             source=f"src{i}", name="Generated Motion", runner="orbit@12", cargo=2,
             attempts=17, wins=i % 4, lineage=dict(parents=["aaq", "aqa"], generation=1, method="splice"))
        for i in range(count)
    ]
    return json.dumps(dict(entries=entries, rejected=list(range(4096)) if count else []), separators=(",", ":"))


def measure(lib, raw, data, native):
    book = om.TechniqueBook(data) if native else None
    samples = []
    for _ in range(26):
        start = time.perf_counter()
        if native:
            result = json.loads(lib.polish("g7-2", raw, 0, native=book))
        else:
            result = json.loads(lib.polish("g7-2", raw, 0, techniques=data))
            json.dumps(result["techniques"], separators=(",", ":"))
        samples.append((time.perf_counter() - start) * 1000)
    return statistics.median(samples[1:]), result["sum"]


def main():
    lib = om.Library()
    lib.add_generated(7, 24)
    raw = json.dumps(json.loads(lib.solve("g7-2", "orbit@12", 150, 12345))["solution"])
    print("entries  snapshot_bytes  json_ms  native_ms")
    for count in (0, 512, 2048, 4096):
        data = snapshot(count)
        old, before = measure(lib, raw, data, False)
        new, after = measure(lib, raw, data, True)
        assert before == after
        print(f"{count:7}  {len(data):14}  {old:7.3f}  {new:9.3f}")


if __name__ == "__main__":
    main()
