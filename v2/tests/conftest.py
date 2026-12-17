"""Shared test setup: the app must see a temporary downloads folder before
config.py is first imported (it reads DOWNLOAD_PATH once)."""

import os
import shutil
import sys
import tempfile
from pathlib import Path

import pytest

V2_DIR = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(V2_DIR))

_DOWNLOADS = Path(tempfile.mkdtemp(prefix='ytdl-test-downloads-'))
os.environ['DOWNLOAD_PATH'] = str(_DOWNLOADS)


@pytest.fixture(scope='session')
def downloads_dir():
    yield _DOWNLOADS
    shutil.rmtree(_DOWNLOADS, ignore_errors=True)
