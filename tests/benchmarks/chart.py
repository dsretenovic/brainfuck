"""Draw chart-light.svg and chart-dark.svg from results.csv."""

import csv
import statistics
from pathlib import Path

HERE = Path(__file__).parent
SHOWN = ["turbofuck", "bropt", "brust", "bfrs"]  # turbofuck and the three with the lowest totals after it.
THEMES = {
    "light": {
        "bars": ["#f47230", "#525252", "#868686", "#b6b6b6"],
        "ink": "#191919", "muted": "#666666", "grid": "#e7e7e7", "axis": "#c2c2c2",
    },
    "dark": {
        "bars": ["#e76624", "#c4c4c4", "#929292", "#636363"],
        "ink": "#efefef", "muted": "#9c9c9c", "grid": "#303030", "axis": "#474747",
    },
}

WIDTH, HEIGHT = 920, 390
LEFT, RIGHT, TOP, BOTTOM = 48, 8, 92, 52
BAR, GAP, RADIUS = 11, 2, 3


def medians(path):
    """Median milliseconds by program, then by interpreter."""
    times = {}
    with open(path, newline="") as file:
        for row in csv.DictReader(file):
            samples = [int(row[key]) for key in row if key.startswith("ns") and row[key]]
            if row["interpreter"] in SHOWN:
                times.setdefault(row["program"], {})[row["interpreter"]] = statistics.median(samples) / 1e6
    return times


def column(x, y, base, color):
    """A bar with a rounded top that stands on the base line."""
    radius = min(RADIUS, base - y)
    return (
        f'<path d="M{x:.1f} {base}V{y + radius:.1f}q0 {-radius:.1f} {radius:.1f} {-radius:.1f}'
        f'h{BAR - 2 * radius:.1f}q{radius:.1f} 0 {radius:.1f} {radius:.1f}V{base}z" fill="{color}"/>'
    )


def draw(times, theme):
    base = HEIGHT - BOTTOM
    height = base - TOP
    slot = (WIDTH - LEFT - RIGHT) / len(times)
    group = len(SHOWN) * BAR + (len(SHOWN) - 1) * GAP

    def text(x, y, words, color="muted", size=12, anchor="start", weight=400):
        return (
            f'<text x="{x:.1f}" y="{y:.1f}" fill="{theme[color]}" font-size="{size}" '
            f'font-weight="{weight}" text-anchor="{anchor}">{words}</text>'
        )

    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {WIDTH} {HEIGHT}" role="img" '
        'font-family="system-ui, -apple-system, \'Segoe UI\', sans-serif">',
        "<title>Time per benchmark. turbofuck has the shortest bar in every group.</title>",
        text(0, 18, "Time per benchmark, lower is better", "ink", 16, weight=600),
        text(
            0, 39,
            "turbofuck and the next three fastest Rust interpreters. Each group is scaled to its slowest, "
            "and the time under each name is turbofuck’s.",
            size=13,
        ),
    ]
    x = 0
    for name, color in zip(SHOWN, theme["bars"]):
        parts.append(f'<rect x="{x}" y="55" width="11" height="11" rx="2" fill="{color}"/>')
        parts.append(text(x + 17, 65, name, "ink" if name == "turbofuck" else "muted", 13, weight=600 if name == "turbofuck" else 400))
        x += 37 + 8 * len(name)
    for percent in range(0, 101, 25):
        y = base - height * percent / 100
        parts.append(f'<path d="M{LEFT} {y:.1f}H{WIDTH - RIGHT}" stroke="{theme["axis" if percent == 0 else "grid"]}"/>')
        parts.append(text(LEFT - 8, y + 4, f"{percent}%", anchor="end"))

    # The closest races come first.
    order = sorted(times, key=lambda program: times[program]["turbofuck"] / max(times[program].values()), reverse=True)
    for index, program in enumerate(order):
        center = LEFT + slot * (index + 0.5)
        slowest = max(times[program].values())
        for place, name in enumerate(SHOWN):
            # Two pixels keep the shortest bars visible.
            size = max(2, height * times[program][name] / slowest)
            parts.append(column(center - group / 2 + place * (BAR + GAP), base - size, base, theme["bars"][place]))
        own = times[program]["turbofuck"]
        parts.append(text(center, base + 20, program, "ink", anchor="middle"))
        parts.append(text(center, base + 37, f"{own:.0f} ms" if own >= 10 else f"{own:.1f} ms", anchor="middle"))
    return "\n".join([*parts, "</svg>"]) + "\n"


def charts():
    times = medians(HERE / "results.csv")
    return {HERE / f"chart-{name}.svg": draw(times, theme) for name, theme in THEMES.items()}


if __name__ == "__main__":
    for path, drawing in charts().items():
        path.write_text(drawing, encoding="utf-8")
