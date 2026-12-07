import {
  Code2,
  Cog,
  Crown,
  Feather,
  Landmark,
  Megaphone,
  PieChart,
  Users,
} from "lucide-react";

import type { AvatarPreset } from "../types";

/** Prefabricated Lucide icons for admin roles. */
export const ROLE_AVATAR_PRESETS: AvatarPreset[] = [
  {
    id: "member",
    labelKey: "avatarPicker.iconLabels.member",
    Icon: Users,
    tone: "plain",
  },
  {
    id: "award",
    labelKey: "avatarPicker.iconLabels.award",
    Icon: Crown,
    tone: "plain",
  },
  {
    id: "terminal",
    labelKey: "avatarPicker.iconLabels.terminal",
    Icon: Code2,
    tone: "plain",
  },
  {
    id: "pen",
    labelKey: "avatarPicker.iconLabels.pen",
    Icon: Feather,
    tone: "plain",
  },
  {
    id: "chart",
    labelKey: "avatarPicker.iconLabels.chart",
    Icon: PieChart,
    tone: "plain",
  },
  {
    id: "headset",
    labelKey: "avatarPicker.iconLabels.headset",
    Icon: Megaphone,
    tone: "plain",
  },
  {
    id: "wrench",
    labelKey: "avatarPicker.iconLabels.wrench",
    Icon: Cog,
    tone: "plain",
  },
  {
    id: "scale",
    labelKey: "avatarPicker.iconLabels.scale",
    Icon: Landmark,
    tone: "plain",
  },
];
