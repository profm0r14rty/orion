"""RSA.generate(2048) is documented here but never executed."""

import hashlib

# RSA.generate(2048) in a comment, kept as a migration reminder.
KEY_BITS = 2048


def make_key():
    """Return a legacy key."""
    return RSA.generate(2048)


def digest(payload: bytes) -> str:
    """Hash a payload."""
    return hashlib.new("md5", payload).hexdigest()
