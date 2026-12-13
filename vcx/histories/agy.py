from pathlib import Path

from .base import History


class Agy(History):
    name = "agy"

    def files(self, home, native_id, hint):
        mains = [p for p in [home / "conversations" / (native_id + ".db")] if p.is_file()]
        files = mains[:]
        files.extend(Path(str(p) + suffix) for p in mains for suffix in ["-wal", "-shm", "-journal"]
                     if Path(str(p) + suffix).is_file())
        files.extend(p for p in (home / "brain" / native_id).rglob("*") if p.is_file())
        return mains, files

    def identity_check(self, native_id):
        return None


HISTORY = Agy()
