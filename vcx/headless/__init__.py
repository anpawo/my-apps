"""How `vcx -p` runs each provider, one module per provider; the modules are listed here once, in VCX's order. A module
whose PROVIDER is None has no background run."""
from . import agy, claude, codex, qwen

PROVIDERS = tuple(module.PROVIDER for module in (claude, codex, qwen, agy) if module.PROVIDER is not None)
FIRST = PROVIDERS[0]
_BY_NAME = {provider.name: provider for provider in PROVIDERS}


def named(name):
    """The provider of this name, or None when no background run knows it."""
    return _BY_NAME.get(name)
