"""Deterministic text vectors for the cognitive layer.

The cognitive modules must work without a model provider: unit tests, offline
installs and the benchmark all need a stable embedding. :func:`hash_embed` is a
feature-hashing bag of tokens — good enough for similarity, clustering and
recall — and callers may inject a real embedder instead.
"""

from __future__ import annotations

import hashlib
import math
import re
from collections.abc import Sequence

DEFAULT_DIM = 64

_LATIN = re.compile(r"[a-z0-9][a-z0-9_\-]*")
_CJK = re.compile(r"[\u4e00-\u9fff]+")

_STOPWORDS = frozenset(
    {
        "the",
        "a",
        "an",
        "and",
        "or",
        "of",
        "to",
        "in",
        "on",
        "for",
        "with",
        "is",
        "are",
        "was",
        "were",
        "be",
        "been",
        "it",
        "this",
        "that",
        "as",
        "at",
        "by",
        "from",
        "we",
        "you",
        "i",
        "的",
        "了",
        "和",
        "与",
        "是",
        "在",
        "有",
        "我",
        "你",
        "他",
        "它",
        "这",
        "那",
    }
)


def token_sequence(text: str) -> list[str]:
    """Flat token sequence for n-gram induction.

    Whitespace-delimited CJK words stay whole; long uninterrupted CJK runs are
    split into characters so n-grams can still span them.
    """
    tokens: list[str] = []
    for chunk in re.split(r"\s+", (text or "").lower()):
        if not chunk:
            continue
        tokens.extend(
            word for word in _LATIN.findall(chunk) if word not in _STOPWORDS
        )
        for run in _CJK.findall(chunk):
            if 1 <= len(run) <= 4:
                if run not in _STOPWORDS:
                    tokens.append(run)
                continue
            tokens.extend(char for char in run if char not in _STOPWORDS)
    return tokens


def tokenize(text: str) -> list[str]:
    """Split text into words, CJK characters and CJK bigrams."""
    lowered = (text or "").lower()
    tokens = token_sequence(lowered)
    for run in _CJK.findall(lowered):
        chars = [char for char in run if char not in _STOPWORDS]
        tokens.extend(chars[index] + chars[index + 1] for index in range(len(chars) - 1))
    return tokens


def _bucket(token: str, dim: int) -> tuple[int, float]:
    digest = hashlib.blake2b(token.encode("utf-8"), digest_size=8).digest()
    value = int.from_bytes(digest, "big")
    return value % dim, 1.0 if (value >> 8) & 1 else -1.0


def hash_embed(text: str, dim: int = DEFAULT_DIM) -> tuple[float, ...]:
    """Feature-hash *text* into a unit-length vector."""
    if dim <= 0:
        raise ValueError("dim must be positive")
    vector = [0.0] * dim
    for token in tokenize(text):
        index, sign = _bucket(token, dim)
        vector[index] += sign
    return _normalize(vector)


def _normalize(vector: Sequence[float]) -> tuple[float, ...]:
    norm = math.sqrt(sum(value * value for value in vector))
    if norm <= 0:
        return tuple(0.0 for _ in vector)
    return tuple(value / norm for value in vector)


def cosine(left: Sequence[float], right: Sequence[float]) -> float:
    """Cosine similarity; zero vectors score 0 instead of raising."""
    if not left or not right or len(left) != len(right):
        return 0.0
    dot = sum(a * b for a, b in zip(left, right, strict=True))
    left_norm = math.sqrt(sum(value * value for value in left))
    right_norm = math.sqrt(sum(value * value for value in right))
    if left_norm <= 0 or right_norm <= 0:
        return 0.0
    return max(-1.0, min(1.0, dot / (left_norm * right_norm)))


def mean_vector(
    vectors: Sequence[Sequence[float]],
    weights: Sequence[float] | None = None,
) -> tuple[float, ...]:
    """Weighted mean of equally sized vectors, re-normalised."""
    usable = [vector for vector in vectors if vector]
    if not usable:
        return ()
    dim = len(usable[0])
    if any(len(vector) != dim for vector in usable):
        raise ValueError("vectors must share one dimension")
    if weights is None:
        weights = [1.0] * len(usable)
    if len(weights) != len(usable):
        raise ValueError("weights must match vectors")
    total = [0.0] * dim
    weight_sum = 0.0
    for vector, weight in zip(usable, weights, strict=True):
        if weight <= 0:
            continue
        weight_sum += weight
        for index, value in enumerate(vector):
            total[index] += value * weight
    if weight_sum <= 0:
        return tuple(0.0 for _ in total)
    return _normalize([value / weight_sum for value in total])


def jaccard(left: Sequence[str], right: Sequence[str]) -> float:
    """Set overlap of two token sequences."""
    left_set = set(left)
    right_set = set(right)
    if not left_set or not right_set:
        return 0.0
    return len(left_set & right_set) / len(left_set | right_set)


__all__ = [
    "DEFAULT_DIM",
    "cosine",
    "hash_embed",
    "jaccard",
    "mean_vector",
    "token_sequence",
    "tokenize",
]
