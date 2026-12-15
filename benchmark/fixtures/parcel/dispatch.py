from rates import postage

EXPRESS_CENTS = 275
MAX_GRAMS = 6000


def quote(grams, express=False):
    if not 0 < grams <= MAX_GRAMS:
        raise ValueError("invalid weight")
    return postage(grams) + (EXPRESS_CENTS if express else 0)
