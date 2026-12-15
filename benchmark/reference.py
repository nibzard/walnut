import csv
import datetime
import sys
from collections import Counter
from decimal import Decimal
from pathlib import Path

root = Path(__file__).resolve().parent
fixtures = root / "fixtures"
for path, unit, value, multiplier in [
    (root.parent / "examples/expenses.csv", "Project", "Amount (EUR)", 100),
    (fixtures / "ledger/ledger.csv", "Unit", "Net cents", 1),
]:
    totals = Counter()
    with path.open() as file:
        rows = list(csv.DictReader(file))
    for row in rows:
        totals[row[unit]] += Decimal(row[value]) * multiplier
    print(path.name, len(rows), sum(totals.values()), totals.most_common(1))
sys.path.insert(0, str(fixtures / "parcel"))
sys.dont_write_bytecode = True
import dispatch

print("parcel", dispatch.MAX_GRAMS, dispatch.quote(750), dispatch.quote(1251, True))
print("retention", datetime.date(2026, 3, 10) + datetime.timedelta(days=46))
