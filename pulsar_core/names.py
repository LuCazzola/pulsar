"""The names that pulsar's own constellations had before 0.3.19. An old name is another word for the new one, and a
team that runs under an old name keeps it."""
NEW = {"dev-cycle": "dev-squad", "nightly-dev": "dev-squad", "hotfix": "bug-squad", "midday-triage": "task-radar",
       "weekly-upkeep": "code-gardeners", "morning-report": "morning-brief"}


def others(name):
    """The other names of a constellation."""
    return [NEW[name]] if name in NEW else [old for old, new in NEW.items() if new == name]


def among(name, there):
    """`name` when it is there, else the other name of it that is, and `name` again when that is not one alone."""
    found = [name] if name in there else [other for other in others(name) if other in there]
    return found[0] if len(found) == 1 else name
