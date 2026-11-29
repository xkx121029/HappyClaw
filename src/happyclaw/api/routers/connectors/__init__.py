"""Connector and agent-binding HTTP API.

The surface is split across submodules; this package keeps the pre-split
module surface (``router`` plus the helpers and models other modules import).
"""

from __future__ import annotations

import logging

from fastapi import APIRouter

from happyclaw.api.routers.connectors import catalog, cli_auth, custom_mcp, instances, oauth
from happyclaw.api.routers.connectors.catalog import (
    detect_weknora_on_happyclaw_host,
    get_catalog,
)
from happyclaw.api.routers.connectors.cli_auth import (
    agently_auth_logout,
    agently_auth_refresh,
    agently_auth_start,
    agently_auth_status,
    connector_cli_status,
    connector_install_cli,
    feishu_cli_user_auth_complete,
    feishu_cli_user_auth_complete_instance,
    feishu_cli_user_auth_start,
    feishu_cli_user_auth_start_instance,
    validate_chat_mcp_servers,
)
from happyclaw.api.routers.connectors.common import (
    _apply_connector_visibility,
    _assert_can_manage_connector,
    _can_manage_connector,
    _connector_service,
    _credentials_preview,
    _custom_name_exists,
    _instance_to_dict,
    _is_public_http_uri,
    _merge_credentials,
    _oauth_callback_html,
    _prepare_credentials,
    _raise_name_taken,
    _resolve_custom_target,
    _schedule_connector_reload,
    _shared_and_visibility,
    _validate_connector_visibility,
)
from happyclaw.api.routers.connectors.custom_mcp import (
    get_custom_mcp,
    patch_custom_mcp_server,
    put_custom_mcp,
    test_custom_mcp,
)
from happyclaw.api.routers.connectors.instances import (
    create_instance,
    delete_instance,
    get_instance,
    list_instances,
    patch_instance,
    refresh_instance,
    test_credentials,
    test_instance,
)
from happyclaw.api.routers.connectors.models import (
    AgentlyAuthResponse,
    CreateInstanceBody,
    CustomMcpPutBody,
    CustomMcpServerPatchBody,
    CustomMcpTestBody,
    ExchangeAuthCodeBody,
    FeishuUserAuthCompleteBody,
    FeishuUserAuthInstanceCompleteBody,
    FeishuUserAuthStartBody,
    OAuthStartBody,
    OAuthStartLegacyBody,
    PatchInstanceBody,
    TestCredentialsBody,
)
from happyclaw.api.routers.connectors.oauth import (
    _begin_oauth_flow,
    _resolve_custom_mcp_oauth_target,
    auth_authorize_url,
    auth_exchange_code,
    auth_info,
    oauth_callback,
    oauth_pending,
    oauth_start_legacy,
    oauth_start_unified,
)

logger = logging.getLogger(__name__)

router = APIRouter()

# Registration order mirrors the pre-split module exactly: literal paths such as
# ``/connectors/oauth/start`` must be registered before parameterised siblings
# like ``/connectors/oauth/{kind}/start``. ``instances`` and ``oauth`` therefore
# expose extra routers for the slices that interleave with other submodules.
router.include_router(catalog.router)
router.include_router(instances.list_router)
router.include_router(custom_mcp.router)
router.include_router(instances.router)
router.include_router(cli_auth.router)
router.include_router(instances.refresh_router)
router.include_router(oauth.auth_router)
router.include_router(oauth.router)

__all__ = [
    "AgentlyAuthResponse",
    "CreateInstanceBody",
    "CustomMcpPutBody",
    "CustomMcpServerPatchBody",
    "CustomMcpTestBody",
    "ExchangeAuthCodeBody",
    "FeishuUserAuthCompleteBody",
    "FeishuUserAuthInstanceCompleteBody",
    "FeishuUserAuthStartBody",
    "OAuthStartBody",
    "OAuthStartLegacyBody",
    "PatchInstanceBody",
    "TestCredentialsBody",
    "_apply_connector_visibility",
    "_assert_can_manage_connector",
    "_begin_oauth_flow",
    "_can_manage_connector",
    "_connector_service",
    "_credentials_preview",
    "_custom_name_exists",
    "_instance_to_dict",
    "_is_public_http_uri",
    "_merge_credentials",
    "_oauth_callback_html",
    "_prepare_credentials",
    "_raise_name_taken",
    "_resolve_custom_mcp_oauth_target",
    "_resolve_custom_target",
    "_schedule_connector_reload",
    "_shared_and_visibility",
    "_validate_connector_visibility",
    "agently_auth_logout",
    "agently_auth_refresh",
    "agently_auth_start",
    "agently_auth_status",
    "auth_authorize_url",
    "auth_exchange_code",
    "auth_info",
    "connector_cli_status",
    "connector_install_cli",
    "create_instance",
    "delete_instance",
    "detect_weknora_on_happyclaw_host",
    "feishu_cli_user_auth_complete",
    "feishu_cli_user_auth_complete_instance",
    "feishu_cli_user_auth_start",
    "feishu_cli_user_auth_start_instance",
    "get_catalog",
    "get_custom_mcp",
    "get_instance",
    "list_instances",
    "logger",
    "oauth_callback",
    "oauth_pending",
    "oauth_start_legacy",
    "oauth_start_unified",
    "patch_custom_mcp_server",
    "patch_instance",
    "put_custom_mcp",
    "refresh_instance",
    "router",
    "test_credentials",
    "test_custom_mcp",
    "test_instance",
    "validate_chat_mcp_servers",
]
