"""Learned modality trust: a stale loser loses weight, and only it."""

from __future__ import annotations

from happyclaw.infra.cognition.fusion import MultimodalFuser
from happyclaw.infra.cognition.schema import Modality, Percept
from happyclaw.infra.cognition.trust import MIN_TRUST, ModalityTrust
from happyclaw.infra.utils.paths import PathLayout


def _trust(tmp_path) -> ModalityTrust:
    return ModalityTrust(PathLayout(tmp_path / "home"), clock=lambda: 1000)


def _stale_pair() -> list[Percept]:
    return [
        Percept(
            id="t1",
            modality=Modality.TEXT,
            content="内存 使用率 98",
            created_at=1000,
        ),
        Percept(
            id="i1",
            modality=Modality.IMAGE,
            content="内存 使用率 62",
            created_at=100,
        ),
    ]


def test_unseen_modality_keeps_its_base_reliability(tmp_path) -> None:
    trust = _trust(tmp_path)

    assert trust.base_factor(Modality.IMAGE) == 1.0
    assert trust.factor(Modality.IMAGE) == 0.8
    assert trust.stats()["adjusted"] == 0


def test_stale_loss_lowers_the_factor(tmp_path) -> None:
    trust = _trust(tmp_path)

    assert trust.record_stale_loss(Modality.IMAGE) == 0.9
    assert trust.base_factor(Modality.IMAGE) == 0.9
    assert trust.factor(Modality.IMAGE) == 0.8 * 0.9


def test_losses_floor_at_min_trust(tmp_path) -> None:
    trust = _trust(tmp_path)
    for _ in range(20):
        trust.record_stale_loss(Modality.IMAGE)

    assert trust.base_factor(Modality.IMAGE) == MIN_TRUST


def test_trust_survives_a_new_instance(tmp_path) -> None:
    paths = PathLayout(tmp_path / "home")
    ModalityTrust(paths, clock=lambda: 1000).record_stale_loss(Modality.IMAGE)

    assert ModalityTrust(paths, clock=lambda: 2000).base_factor(Modality.IMAGE) == 0.9


def test_fuser_learns_from_a_stale_conflict(tmp_path) -> None:
    trust = _trust(tmp_path)
    context = MultimodalFuser(trust=trust).fuse(_stale_pair())

    assert context.conflicts and context.conflicts[0].stale
    assert trust.base_factor(Modality.IMAGE) == 0.9
    # The newer reading won on time; that is not evidence against text.
    assert trust.base_factor(Modality.TEXT) == 1.0


def test_fresh_win_restores_part_of_the_factor(tmp_path) -> None:
    trust = _trust(tmp_path)
    trust.record_stale_loss(Modality.IMAGE)

    assert trust.record_stale_win(Modality.IMAGE) == 0.9 * 1.05
    assert trust.base_factor(Modality.IMAGE) == 0.9 * 1.05


def test_wins_cap_at_the_prior(tmp_path) -> None:
    trust = _trust(tmp_path)
    for _ in range(10):
        trust.record_stale_win(Modality.IMAGE)

    assert trust.base_factor(Modality.IMAGE) == 1.0


def test_fuser_restores_trust_when_the_modality_is_fresher(tmp_path) -> None:
    trust = _trust(tmp_path)
    fuser = MultimodalFuser(trust=trust)
    fuser.fuse(_stale_pair())
    assert trust.base_factor(Modality.IMAGE) == 0.9

    fuser.fuse(
        [
            Percept(id="t2", modality=Modality.TEXT, content="内存 使用率 62", created_at=100),
            Percept(id="i2", modality=Modality.IMAGE, content="内存 使用率 98", created_at=1000),
        ]
    )

    assert trust.base_factor(Modality.IMAGE) == 0.9 * 1.05
    assert trust.base_factor(Modality.TEXT) == 0.9


def test_fuser_without_trust_keeps_static_weights(tmp_path) -> None:
    context = MultimodalFuser().fuse(_stale_pair())

    assert context.conflicts and context.conflicts[0].stale
    assert _trust(tmp_path).stats()["adjusted"] == 0
