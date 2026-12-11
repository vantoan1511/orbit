"""PE embedded application manifest extraction and execution-level parsing."""

from __future__ import annotations

import re
from typing import Literal, Optional

InstallerExecutionLevel = Literal[
    "asInvoker",
    "highestAvailable",
    "requireAdministrator",
    "unknown",
]

EXECUTION_LEVEL_PATTERN = re.compile(
    r"""<requestedExecutionLevel\s+[^>]*level=["']([^"']+)["']""",
    re.IGNORECASE,
)

KNOWN_EXECUTION_LEVELS: dict[str, InstallerExecutionLevel] = {
    "asInvoker": "asInvoker",
    "highestAvailable": "highestAvailable",
    "requireAdministrator": "requireAdministrator",
}


def parse_installer_execution_level(manifest_xml: str) -> InstallerExecutionLevel:
    """Parse requestedExecutionLevel from a Windows PE manifest XML string."""
    match = EXECUTION_LEVEL_PATTERN.search(manifest_xml)
    if not match:
        return "unknown"
    return KNOWN_EXECUTION_LEVELS.get(match.group(1), "unknown")


def extract_manifest_xml(exe_bytes: bytes) -> Optional[str]:
    """Scan raw PE executable bytes for an embedded manifest XML containing requestedExecutionLevel."""
    text = exe_bytes.decode("latin-1")
    match = EXECUTION_LEVEL_PATTERN.search(text)
    if not match:
        return None

    level_index = match.start()
    assembly_start = text.rfind("<assembly", 0, level_index)
    assembly_end = text.find("</assembly>", level_index)
    if assembly_start != -1 and assembly_end != -1 and assembly_end > assembly_start:
        return text[assembly_start : assembly_end + len("</assembly>")]

    tag_start = text.rfind("<requestedExecutionLevel", 0, level_index)
    tag_end = text.find(">", level_index)
    if tag_start != -1 and tag_end != -1:
        return text[tag_start : tag_end + 1]

    return None
