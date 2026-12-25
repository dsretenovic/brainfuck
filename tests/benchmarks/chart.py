"""Draw the same per-program comparison in both GitHub themes."""

from html import escape

THEMES = {
    "light": ("#ffffff", "#191919", "#595959", "#e15717", "#7b838d", "#e8ebee"),
    "dark": ("#0d1117", "#f0f3f6", "#b0bac5", "#ff8748", "#919dab", "#292f37"),
}


def draw(rows, revision, host, theme):
    background, ink, muted, orange, gray, line = THEMES[theme]
    width, top, step = 880, 118, 40
    height = top + step * len(rows) + 12
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" role="img" '
        'font-family="system-ui, -apple-system, Segoe UI, sans-serif">',
        "<title>Non-JIT median wall time in milliseconds. Lower is faster.</title>",
        f'<rect width="{width}" height="{height}" rx="10" fill="{background}"/>',
    ]

    def text(x, y, words, color=muted, size=14, weight=400, anchor="start"):
        parts.append(
            f'<text x="{x}" y="{y}" fill="{color}" font-size="{size}" font-weight="{weight}" '
            f'text-anchor="{anchor}">{escape(words)}</text>'
        )

    def bar(x, y, length, color, h=8):
        parts.append(f'<rect x="{x}" y="{y}" width="{length:.2f}" height="{h}" rx="2" fill="{color}"/>')

    text(20, 31, "Non-JIT  /  Standard programs", ink, 20, 650)
    text(860, 31, f"turbofuck {revision[:7]}   ·   {host}", anchor="end")
    text(20, 57, "Median milliseconds, lower is faster. Each pair has its own scale. Only matching output counts.")
    text(20, 95, "Program", ink, weight=600)
    bar(218, 85, 12, orange, 12)
    text(238, 95, "turbofuck", ink, weight=600)
    bar(354, 85, 12, gray, 12)
    text(374, 95, "Fastest rival", ink, weight=600)
    text(623, 95, "turbofuck", ink, weight=600, anchor="end")
    text(732, 95, "Rival", ink, weight=600, anchor="end")
    text(757, 95, "Interpreter", ink, weight=600)
    for i, (program, own, rival, other) in enumerate(rows):
        y = top + i * step
        parts.append(f'<path d="M20 {y-7}H860" stroke="{line}"/>')
        text(20, y + 18, program, ink, 14, 500)
        scale = 296 / max(own, other)
        bar(218, y + 3, own * scale, orange)
        bar(218, y + 15, other * scale, gray)
        text(623, y + 18, f"{own:,.2f}", ink, weight=700 if own <= other else 400, anchor="end")
        text(732, y + 18, f"{other:,.2f}", ink, weight=700 if other <= own else 400, anchor="end")
        text(757, y + 18, rival)
    return "\n".join([*parts, "</svg>"]) + "\n"


if __name__ == "__main__":
    raise SystemExit("Run tests/benchmarks/report.py to update both charts and all tables together.")
