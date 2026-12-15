FREE_GRAMS = 750
STEP_GRAMS = 250
STEP_CENTS = 85
BASE_CENTS = 320


def postage(grams):
    extra = max(0, grams - FREE_GRAMS)
    steps = (extra + STEP_GRAMS - 1) // STEP_GRAMS
    return BASE_CENTS + steps * STEP_CENTS
