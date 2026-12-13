"""Each provider's native history files, one module per provider; the modules are listed here once, in VCX's order."""
from . import agy, claude, codex, qwen

HISTORIES = tuple(module.HISTORY for module in (claude, codex, qwen, agy))
_BY_NAME = {history.name: history for history in HISTORIES}


def named(provider):
    if provider not in _BY_NAME:
        raise ValueError("Unsupported native history provider")
    return _BY_NAME[provider]
