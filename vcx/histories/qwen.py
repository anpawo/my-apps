from .base import History


class Qwen(History):
    name = "qwen"

    def files(self, home, native_id, hint):
        return None

    def identity_check(self, native_id):
        return None


HISTORY = Qwen()
