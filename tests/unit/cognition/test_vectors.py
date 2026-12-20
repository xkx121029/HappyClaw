"""Vectors: determinism, similarity and CJK tokenisation."""

from __future__ import annotations

import math

from happyclaw.infra.cognition.vectors import (
    DEFAULT_DIM,
    cosine,
    hash_embed,
    jaccard,
    mean_vector,
    tokenize,
)


def test_hash_embed_is_deterministic_and_normalised() -> None:
    first = hash_embed("deploy service failure")
    second = hash_embed("deploy service failure")
    assert first == second
    assert len(first) == DEFAULT_DIM
    assert math.isclose(math.sqrt(sum(value * value for value in first)), 1.0, rel_tol=1e-6)


def test_cosine_and_mean_vector() -> None:
    left = hash_embed("deploy failure")
    right = hash_embed("deploy failure")
    other = hash_embed("budget approval")
    assert math.isclose(cosine(left, right), 1.0, rel_tol=1e-6)
    assert cosine(left, other) < 0.9

    merged = mean_vector([left, right], [1.0, 1.0])
    assert len(merged) == DEFAULT_DIM
    assert math.isclose(cosine(merged, left), 1.0, rel_tol=1e-6)
    assert cosine((), left) == 0.0


def test_tokenize_keeps_latin_words_and_cjk_bigrams() -> None:
    tokens = tokenize("Deploy 服务 失败 retry_2")
    assert "deploy" in tokens
    assert "retry_2" in tokens
    assert "服务" in tokens
    assert "失败" in tokens


def test_jaccard() -> None:
    assert jaccard(["a", "b"], ["a", "b", "c"]) == 2 / 3
    assert jaccard([], ["a"]) == 0.0
