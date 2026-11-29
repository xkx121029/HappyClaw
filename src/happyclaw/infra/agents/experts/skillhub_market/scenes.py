"""Scene ordering and presentation mapping for SkillHub skillsets."""

from __future__ import annotations

# Product nav order for expert market scene tabs (matches dashboard copy).
_SCENE_ORDER = (
    "ecommerce",
    "finance",
    "content-creation",
    "lifestyle",
    "marketing",
    "mysticism",
    "academic",
    "legal",
    "tech",
    "education",
    "healthcare",
    "hr",
    "media",
    "design",
)


def market_expert_id(slug: str) -> str:
    """Expert directory id for a SkillHub skillset. The id is the skillset slug."""
    return slug


def _ordered_scenes(present: set[str]) -> list[str]:
    ordered = [scene for scene in _SCENE_ORDER if scene in present]
    extras = sorted(scene for scene in present if scene not in _SCENE_ORDER)
    return ordered + extras


def _scene_icon_name(scene: str) -> str:
    mapping = {
        "academic": "book-open",
        "content-creation": "pen-tool",
        "design": "palette",
        "ecommerce": "globe",
        "education": "book-open",
        "finance": "candlestick-chart",
        "healthcare": "heart",
        "lifestyle": "heart",
        "marketing": "trending-up",
        "mysticism": "sparkles",
        "tech": "cpu",
        "media": "video",
        "legal": "file-text",
        "hr": "user",
        "office": "presentation",
        "data": "trending-up",
    }
    return mapping.get(scene, "zap")


def _scene_color(scene: str) -> str:
    mapping = {
        "academic": "#4f46e5",
        "content-creation": "#c026d3",
        "design": "#db2777",
        "ecommerce": "#16a34a",
        "education": "#2563eb",
        "finance": "#059669",
        "healthcare": "#dc2626",
        "lifestyle": "#f97316",
        "marketing": "#ca8a04",
        "mysticism": "#7c3aed",
        "tech": "#2563eb",
        "media": "#db2777",
        "legal": "#0f766e",
        "hr": "#7c3aed",
        "office": "#ea580c",
        "data": "#0891b2",
    }
    return mapping.get(scene, "#6366f1")
