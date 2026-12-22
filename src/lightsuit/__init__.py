# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Lightsuit: any AI puts it on and works on your Windows desktop while you watch."""

import os

from .credit import AUTHOR, check

__version__ = "0.5.0"
__author__ = AUTHOR
check()
os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")  # or numpy sets 500 MB aside for large matrices
