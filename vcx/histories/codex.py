import json
import os
import stat
import uuid

from .base import History
from .paths import rooted_path

MAX_HEADER_BYTES = 8 * 1024 * 1024


class Codex(History):
    name = "codex"

    def files(self, home, native_id, hint):
        mains = [p for folder in ["sessions", "archived_sessions"]
                 for p in (home / folder).rglob("*" + native_id + ".jsonl")]
        if hint:
            current = rooted_path(hint, home)
            if not current.is_relative_to(home) or current.suffix != ".jsonl":
                raise ValueError("Unsafe Codex history hint")
            if current.is_file():
                mains.append(current)
        for main in set(mains):
            validate_source(main, native_id)
        return mains, mains[:]

    def identity_check(self, native_id):
        return lambda source: validate_header(source.readline(MAX_HEADER_BYTES + 1), native_id)


def validate_source(path, native_id):
    descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW)
    with os.fdopen(descriptor, "rb") as source:
        info = os.fstat(source.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid():
            raise ValueError("Unsafe native history source")
        header = source.readline(MAX_HEADER_BYTES + 1)
    validate_header(header, native_id)


def validate_header(header, native_id):
    if len(header) > MAX_HEADER_BYTES:
        raise ValueError("Codex history identity header exceeds validation limit")
    metadata = json.loads(header)
    if metadata.get("type") != "session_meta" or str(uuid.UUID(metadata["payload"]["id"])) != native_id:
        raise ValueError("Codex history identity does not match its source")


HISTORY = Codex()
