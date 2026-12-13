from .base import History


class Claude(History):
    name = "claude"

    def files(self, home, native_id, hint):
        mains = list((home / "projects").glob("*/" + native_id + ".jsonl"))
        files = mains[:]
        for main in mains:
            files.extend(p for p in main.with_suffix("").rglob("*") if p.is_file())
        files.extend(p for p in (home / "file-history" / native_id).rglob("*") if p.is_file())
        return mains, files

    def identity_check(self, native_id):
        return None


HISTORY = Claude()
