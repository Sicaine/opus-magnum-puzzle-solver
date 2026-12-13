"""Partition by puzzle ID before sampling. Keep the requested mass per stratum."""
def training_tasks(mapping, train_gen, train_lb):
    allowed = set(train_gen) | set(train_lb)
    return {k: v for k, v in mapping.items() if v in allowed}


def weights(names, ids, puzzles, lo, hi, share, expert):
    if not names:
        raise ValueError("No training layouts. Increase --layouts-per-puzzle or --teacher-ms.")
    result = [0.] * len(names)
    groups = {False: [], True: []}
    for i, name in enumerate(names):
        pid = ids[name]
        lb = pid.startswith("lb:")
        if lb or lo <= (puzzles[pid].get("difficulty") or 0) <= hi:
            groups[lb].append(i)
    if not any(groups.values()):
        raise ValueError("Curriculum excludes every generated task. Widen the difficulty range.")
    for lb, indices in groups.items():
        mass = (share if lb else 1 - share) if groups[not lb] else 1.
        known = [i for i in indices if names[i].startswith(("solver:", "result:", "lbdemo:"))]
        unknown = [i for i in indices if names[i].startswith("layout:")]
        for subset, ratio in ((known, expert), (unknown, 1 - expert)):
            if subset:
                for i in subset:
                    result[i] = mass * (ratio if known and unknown else 1.) / len(subset)
    return result
