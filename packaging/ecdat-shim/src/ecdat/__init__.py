"""The `ecdat` console script: a migration notice, never a scanner.

ECDAT was the Python Enterprise Cryptographic Discovery and Analysis Tool. Orion
is its native replacement, but the command line changed, so forwarding the old
flags to `orion` would silently mis-scan or mis-parse output. This shim prints
one screen of instructions to stderr and exits with status 2.
"""

import sys

__all__ = ["main", "NOTICE"]

NOTICE = """\
ECDAT is now Orion.
===================

`ecdat` is a compatibility shim and no longer scans anything. Orion's flags and
output formats differ, so this command does not forward arguments to it.

Install the native Orion binary:

    pipx install orion-scan
    uvx orion-scan              # run it without installing

Then use:

    orion scan <path>           # scan a directory or an https:// repository
    orion scan <path> -f cbom   # write a CycloneDX 1.6 CBOM
    orion tui                   # interactive terminal dashboard
    orion --help                # every command and flag

Project and documentation: https://github.com/profm0r14rty/orion
"""


def main(argv=None):
    """Print the migration notice to stderr and return the exit status 2.

    Arguments are accepted but deliberately ignored: the old interface is not
    compatible, so pretending to run a scan would be worse than stopping here.
    """
    del argv
    sys.stderr.write(NOTICE)
    return 2


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
