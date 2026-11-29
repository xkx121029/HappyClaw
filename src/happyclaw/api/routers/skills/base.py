"""Skills router mount point — the single ``APIRouter`` shared by submodules.

Kept dependency-free so the endpoint submodules (``read`` / ``write`` /
``toggle`` / ``hub``) can all decorate the same router instance without
circular imports. ``__init__`` imports the route-carrying submodules in the
pre-split file order so FastAPI route registration order is preserved.
"""

from __future__ import annotations

from fastapi import APIRouter

router = APIRouter()
