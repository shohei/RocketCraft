#!/usr/bin/env python3
"""Record release downloads and repository traffic as CSV files in the given folder.

Run once a day by .github/workflows/stats.yml. Needs the GitHub CLI. GitHub keeps only the total of
downloads, and traffic for 14 days. Reading traffic needs TRAFFIC_TOKEN, a token with the
Administration (read) permission; without it only downloads are recorded.
"""
import csv, json, os, subprocess, sys
from collections import defaultdict
from datetime import datetime, timezone
from pathlib import Path

REPO = "shohei/RocketCraft"
out = Path(sys.argv[1])
today = datetime.now(timezone.utc).date().isoformat()


def api(path, token=None):
    env = {**os.environ, "GH_TOKEN": token} if token else None
    text = subprocess.run(["gh", "api", "--paginate", "--slurp", path], env=env, check=True, stdout=subprocess.PIPE, text=True).stdout
    return json.loads(text)


def read(name):
    file = out / name
    if not file.exists():
        return []
    with file.open(newline="") as f:
        return list(csv.reader(f))[1:]


def write(name, head, rows):
    with (out / name).open("w", newline="") as f:
        csv.writer(f, lineterminator="\n").writerows([head, *rows])


def table(head, rows):
    return "\n".join("| " + " | ".join(map(str, r)) + " |" for r in [head, ["---"] * len(head), *rows])


# Downloads: the totals as they stand today.
now = [
    [today, release["tag_name"], asset["name"], str(asset["download_count"])]
    for page in api(f"repos/{REPO}/releases?per_page=100")
    for release in page
    for asset in release["assets"]
]
downloads = [r for r in read("downloads.csv") if r[0] != today] + now
write("downloads.csv", ["date", "version", "file", "total"], downloads)

# Traffic: one row a day. The last 14 days are read again, because the newest day is incomplete.
token = os.environ.get("TRAFFIC_TOKEN")
if token:
    traffic = {r[0]: r[1:] for r in read("traffic.csv")}
    days = defaultdict(lambda: ["0"] * 4)
    for at, kind in ((0, "views"), (2, "clones")):
        for day in api(f"repos/{REPO}/traffic/{kind}", token)[0][kind]:
            days[day["timestamp"][:10]][at : at + 2] = [str(day["count"]), str(day["uniques"])]
    traffic.update(days)
    write("traffic.csv", ["date", "views", "visitors", "clones", "cloners"], [[d, *traffic[d]] for d in sorted(traffic)])
    referrers = [r for r in read("referrers.csv") if r[0] != today]
    referrers += [[today, r["referrer"], str(r["count"]), str(r["uniques"])] for r in api(f"repos/{REPO}/traffic/popular/referrers", token)[0]]
    write("referrers.csv", ["date", "referrer", "views_14_days", "visitors_14_days"], referrers)
else:
    print("TRAFFIC_TOKEN is not set: traffic was not recorded")

# Summary
totals, versions, files = defaultdict(int), defaultdict(int), defaultdict(dict)
for date, _, file, total in downloads:
    totals[date] += int(total)
    files[date][file] = int(total)
for _, version, _, total in now:
    versions[version] += int(total)
dates = sorted(totals)
# The change is counted file by file, so that deleting a release does not lower it.
daily = [
    [d, totals[d], sum(n - files[p].get(file, 0) for file, n in files[d].items()) if p else ""]
    for p, d in zip([None, *dates], dates)
]
traffic = [r[:3] for r in read("traffic.csv")]
by_number = sorted(versions.items(), key=lambda v: [int(n) if n.isdigit() else 0 for n in v[0].lstrip("v").split(".")], reverse=True)
(out / "README.md").write_text(f"""# RocketCraft statistics

Recorded once a day by `.github/workflows/stats.yml`, last on {today} (UTC).
Downloads include automatic updates, repeated downloads and bots. Installs with apt and dnf are not counted.

## Downloads by version

{table(["Version", "Downloads"], by_number)}

## Downloads by day

{table(["Date", "Total", "New"], daily[:-31:-1])}

## Repository views

{table(["Date", "Views", "Visitors"], traffic[:-31:-1]) if traffic else "Not recorded."}
""")
print(f"{today}: {totals[today]} downloads")
