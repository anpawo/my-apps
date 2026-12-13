import os
from pathlib import Path


def validate_ancestors(path):
    path = Path(os.path.abspath(path))
    for ancestor in [path, *path.parents]:
        if ancestor.is_symlink():
            raise ValueError("Symlink archive path is unsafe")
    return path


def rooted_path(path, root):
    base = validate_ancestors(Path(root).resolve())
    candidate = Path(os.path.abspath(path))
    for ancestor in [candidate, *candidate.parents]:
        if ancestor.resolve() == base:
            return validate_ancestors(base / candidate.relative_to(ancestor))
    raise ValueError("Artifact is outside its native history root")
