"""Database services — RepoBundle and SharedServices DI container."""

from __future__ import annotations

from dataclasses import dataclass
from functools import cached_property
from typing import Any

from happyclaw.config import HappyClawConfig
from happyclaw.infra.crypto.sealed_repos import (
    SealedBackendRepo,
    SealedProviderRepo,
    SealedVoiceProviderRepo,
)
from happyclaw.infra.db.pool import DatabasePool
from happyclaw.infra.db.repos.agents import AgentRepo
from happyclaw.infra.db.repos.audit import AuditRepo
from happyclaw.infra.db.repos.auth_challenges import AuthChallengeRepo
from happyclaw.infra.db.repos.backends import BackendRepo
from happyclaw.infra.db.repos.bao_messages import BaoMessageRepo
from happyclaw.infra.db.repos.bao_proactive import BaoProactiveRepo
from happyclaw.infra.db.repos.bao_tasks import BaoTaskRepo
from happyclaw.infra.db.repos.bridge_connections import BridgeConnectionRepo
from happyclaw.infra.db.repos.care_push import CarePushRepo
from happyclaw.infra.db.repos.channels import ChannelRepo
from happyclaw.infra.db.repos.connectors import ConnectorRepo
from happyclaw.infra.db.repos.control_files import ControlFileRepo
from happyclaw.infra.db.repos.cron import CronJobRepo
from happyclaw.infra.db.repos.cron_runs import CronRunRepo
from happyclaw.infra.db.repos.invites import InviteRepo
from happyclaw.infra.db.repos.knowledge import KnowledgeRepo
from happyclaw.infra.db.repos.proactive_care_config import ProactiveCareConfigRepo
from happyclaw.infra.db.repos.profile_avatars import ProfileAvatarRepo
from happyclaw.infra.db.repos.projects import ProjectRepo
from happyclaw.infra.db.repos.providers import ProviderRepo
from happyclaw.infra.db.repos.published_experts import PublishedExpertRepo
from happyclaw.infra.db.repos.resource_group_grants import ResourceGroupGrantRepo
from happyclaw.infra.db.repos.runs import RunRepo
from happyclaw.infra.db.repos.secrets import SecretRepo
from happyclaw.infra.db.repos.sessions import SessionRepo
from happyclaw.infra.db.repos.settings import SettingsRepo
from happyclaw.infra.db.repos.skill_packages import SkillPackageRepo
from happyclaw.infra.db.repos.sso import SsoRepo
from happyclaw.infra.db.repos.teams import TeamRepo
from happyclaw.infra.db.repos.thread_messages import ThreadMessageRepo
from happyclaw.infra.db.repos.threads import ThreadRepo
from happyclaw.infra.db.repos.trajectory_events import TrajectoryEventRepo
from happyclaw.infra.db.repos.usage import UsageRepo
from happyclaw.infra.db.repos.user_group_members import UserGroupMemberRepo
from happyclaw.infra.db.repos.user_groups import UserGroupRepo
from happyclaw.infra.db.repos.user_policies import UserPolicyRepo
from happyclaw.infra.db.repos.user_recovery_codes import UserRecoveryCodeRepo
from happyclaw.infra.db.repos.user_totp import UserTotpRepo
from happyclaw.infra.db.repos.user_webauthn import UserWebauthnRepo
from happyclaw.infra.db.repos.users import UserRepo
from happyclaw.infra.db.repos.voice_providers import VoiceProviderRepo
from happyclaw.infra.utils.paths import PathLayout


@dataclass(frozen=True)
class RepoBundle:
    db: DatabasePool

    user_repo: UserRepo
    user_policy_repo: UserPolicyRepo
    invite_repo: InviteRepo
    agent_repo: AgentRepo
    provider_repo: SealedProviderRepo
    channel_repo: ChannelRepo
    cron_repo: CronJobRepo
    cron_run_repo: CronRunRepo
    session_repo: SessionRepo
    thread_repo: ThreadRepo
    thread_message_repo: ThreadMessageRepo
    project_repo: ProjectRepo
    bao_task_repo: BaoTaskRepo
    bao_message_repo: BaoMessageRepo
    bao_proactive_repo: BaoProactiveRepo
    team_repo: TeamRepo
    run_repo: RunRepo
    trajectory_event_repo: TrajectoryEventRepo
    secret_repo: SecretRepo
    audit_repo: AuditRepo
    usage_repo: UsageRepo
    settings_repo: SettingsRepo
    storage_backend_repo: SealedBackendRepo
    bridge_connection_repo: BridgeConnectionRepo
    connector_repo: ConnectorRepo
    skill_package_repo: SkillPackageRepo
    published_expert_repo: PublishedExpertRepo
    knowledge_repo: KnowledgeRepo
    voice_provider_repo: SealedVoiceProviderRepo
    care_push_repo: CarePushRepo
    proactive_care_config_repo: ProactiveCareConfigRepo
    sso_repo: SsoRepo
    user_group_repo: UserGroupRepo
    user_group_member_repo: UserGroupMemberRepo
    resource_group_grant_repo: ResourceGroupGrantRepo
    user_totp_repo: UserTotpRepo
    user_webauthn_repo: UserWebauthnRepo
    user_recovery_code_repo: UserRecoveryCodeRepo
    auth_challenge_repo: AuthChallengeRepo
    profile_avatar_repo: ProfileAvatarRepo
    control_file_repo: ControlFileRepo

    @classmethod
    def from_pool(cls, db: DatabasePool) -> RepoBundle:
        secret_repo = SecretRepo(db)
        return cls(
            db=db,
            user_repo=UserRepo(db),
            user_policy_repo=UserPolicyRepo(db),
            invite_repo=InviteRepo(db),
            agent_repo=AgentRepo(db),
            provider_repo=SealedProviderRepo(ProviderRepo(db), secret_repo),
            channel_repo=ChannelRepo(db),
            cron_repo=CronJobRepo(db),
            cron_run_repo=CronRunRepo(db),
            session_repo=SessionRepo(db),
            thread_repo=ThreadRepo(db),
            thread_message_repo=ThreadMessageRepo(db),
            project_repo=ProjectRepo(db),
            bao_task_repo=BaoTaskRepo(db),
            bao_message_repo=BaoMessageRepo(db),
            bao_proactive_repo=BaoProactiveRepo(db),
            team_repo=TeamRepo(db),
            run_repo=RunRepo(db),
            trajectory_event_repo=TrajectoryEventRepo(db),
            secret_repo=secret_repo,
            audit_repo=AuditRepo(db),
            usage_repo=UsageRepo(db),
            settings_repo=SettingsRepo(db),
            storage_backend_repo=SealedBackendRepo(BackendRepo(db), secret_repo),
            bridge_connection_repo=BridgeConnectionRepo(db),
            connector_repo=ConnectorRepo(db),
            skill_package_repo=SkillPackageRepo(db),
            published_expert_repo=PublishedExpertRepo(db),
            knowledge_repo=KnowledgeRepo(db),
            voice_provider_repo=SealedVoiceProviderRepo(VoiceProviderRepo(db), secret_repo),
            care_push_repo=CarePushRepo(db),
            proactive_care_config_repo=ProactiveCareConfigRepo(db),
            sso_repo=SsoRepo(db),
            user_group_repo=UserGroupRepo(db),
            user_group_member_repo=UserGroupMemberRepo(db),
            resource_group_grant_repo=ResourceGroupGrantRepo(db),
            user_totp_repo=UserTotpRepo(db),
            user_webauthn_repo=UserWebauthnRepo(db),
            user_recovery_code_repo=UserRecoveryCodeRepo(db),
            auth_challenge_repo=AuthChallengeRepo(db),
            profile_avatar_repo=ProfileAvatarRepo(db),
            control_file_repo=ControlFileRepo(db),
        )


@dataclass(frozen=True)
class SharedServices:
    paths: PathLayout
    config: HappyClawConfig
    repos: RepoBundle

    @property
    def db(self) -> DatabasePool:
        return self.repos.db

    @property
    def user_repo(self) -> UserRepo:
        return self.repos.user_repo

    @property
    def user_policy_repo(self) -> UserPolicyRepo:
        return self.repos.user_policy_repo

    @property
    def invite_repo(self) -> InviteRepo:
        return self.repos.invite_repo

    @property
    def agent_repo(self) -> AgentRepo:
        return self.repos.agent_repo

    @property
    def provider_repo(self) -> SealedProviderRepo:
        return self.repos.provider_repo

    @property
    def channel_repo(self) -> ChannelRepo:
        return self.repos.channel_repo

    @property
    def cron_repo(self) -> CronJobRepo:
        return self.repos.cron_repo

    @property
    def session_repo(self) -> SessionRepo:
        return self.repos.session_repo

    @property
    def thread_repo(self) -> ThreadRepo:
        return self.repos.thread_repo

    @property
    def thread_message_repo(self) -> ThreadMessageRepo:
        return self.repos.thread_message_repo

    @property
    def project_repo(self) -> ProjectRepo:
        return self.repos.project_repo

    @property
    def bao_task_repo(self) -> BaoTaskRepo:
        return self.repos.bao_task_repo

    @property
    def bao_message_repo(self) -> BaoMessageRepo:
        return self.repos.bao_message_repo

    @property
    def bao_proactive_repo(self) -> BaoProactiveRepo:
        return self.repos.bao_proactive_repo

    @property
    def team_repo(self) -> TeamRepo:
        return self.repos.team_repo

    @property
    def run_repo(self) -> RunRepo:
        return self.repos.run_repo

    @property
    def trajectory_event_repo(self) -> TrajectoryEventRepo:
        return self.repos.trajectory_event_repo

    @property
    def secret_repo(self) -> SecretRepo:
        return self.repos.secret_repo

    @property
    def audit_repo(self) -> AuditRepo:
        return self.repos.audit_repo

    @property
    def usage_repo(self) -> UsageRepo:
        return self.repos.usage_repo

    @property
    def settings_repo(self) -> SettingsRepo:
        return self.repos.settings_repo

    @property
    def storage_backend_repo(self) -> SealedBackendRepo:
        return self.repos.storage_backend_repo

    @property
    def bridge_connection_repo(self) -> BridgeConnectionRepo:
        return self.repos.bridge_connection_repo

    @property
    def connector_repo(self) -> ConnectorRepo:
        return self.repos.connector_repo

    @property
    def skill_package_repo(self) -> SkillPackageRepo:
        return self.repos.skill_package_repo

    @property
    def published_expert_repo(self) -> PublishedExpertRepo:
        return self.repos.published_expert_repo

    @property
    def knowledge_repo(self) -> KnowledgeRepo:
        return self.repos.knowledge_repo

    @property
    def voice_provider_repo(self) -> SealedVoiceProviderRepo:
        return self.repos.voice_provider_repo

    @property
    def care_push_repo(self) -> CarePushRepo:
        return self.repos.care_push_repo

    @property
    def proactive_care_config_repo(self) -> ProactiveCareConfigRepo:
        return self.repos.proactive_care_config_repo

    @property
    def sso_repo(self) -> SsoRepo:
        return self.repos.sso_repo

    @property
    def user_totp_repo(self) -> UserTotpRepo:
        return self.repos.user_totp_repo

    @property
    def user_webauthn_repo(self) -> UserWebauthnRepo:
        return self.repos.user_webauthn_repo

    @property
    def user_recovery_code_repo(self) -> UserRecoveryCodeRepo:
        return self.repos.user_recovery_code_repo

    @property
    def auth_challenge_repo(self) -> AuthChallengeRepo:
        return self.repos.auth_challenge_repo

    @property
    def profile_avatar_repo(self) -> ProfileAvatarRepo:
        return self.repos.profile_avatar_repo

    @property
    def control_file_repo(self) -> ControlFileRepo:
        return self.repos.control_file_repo

    @cached_property
    def owner(self) -> Any:
        """Single-user owner resolver (see ``infra.users.owner``).

        Cached for the lifetime of this services bundle so the owner row is
        resolved once per control-plane DB.
        """
        from happyclaw.infra.users.owner import OwnerIdentityService

        return OwnerIdentityService(self)

    def avatars(self, kind: str) -> Any:
        from happyclaw.infra.users.profile_avatar import AvatarNamespace

        return AvatarNamespace(self.profile_avatar_repo, kind)


def build_shared_services(
    *, db: DatabasePool, paths: PathLayout, config: HappyClawConfig
) -> SharedServices:
    return SharedServices(
        paths=paths,
        config=config,
        repos=RepoBundle.from_pool(db),
    )
