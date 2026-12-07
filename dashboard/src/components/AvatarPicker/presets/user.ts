import { UserRound } from "lucide-react";

import adminPortrait from "../../../assets/avatars/admin.png";
import bossPortrait from "../../../assets/avatars/boss.png";
import doctorPortrait from "../../../assets/avatars/doctor.png";
import financePortrait from "../../../assets/avatars/finance.png";
import nursePortrait from "../../../assets/avatars/nurse.png";
import opsPortrait from "../../../assets/avatars/ops.png";
import staffPortrait from "../../../assets/avatars/staff.png";
import studentPortrait from "../../../assets/avatars/student.png";
import supportPortrait from "../../../assets/avatars/support.png";
import teacherPortrait from "../../../assets/avatars/teacher.png";
import type { AvatarPreset } from "../types";

/** Prefabricated portraits for users / groups (personal settings). */
export const USER_AVATAR_PRESETS: AvatarPreset[] = [
  {
    id: "user",
    labelKey: "avatarPicker.iconLabels.user",
    bg: "#e8f1ff",
    fg: "#175cd3",
    Icon: UserRound,
    tone: "tinted",
  },
  {
    id: "admin",
    labelKey: "avatarPicker.iconLabels.admin",
    src: adminPortrait,
  },
  {
    id: "staff",
    labelKey: "avatarPicker.iconLabels.staff",
    src: staffPortrait,
  },
  {
    id: "doctor",
    labelKey: "avatarPicker.iconLabels.doctor",
    src: doctorPortrait,
  },
  {
    id: "nurse",
    labelKey: "avatarPicker.iconLabels.nurse",
    src: nursePortrait,
  },
  {
    id: "student",
    labelKey: "avatarPicker.iconLabels.student",
    src: studentPortrait,
  },
  {
    id: "teacher",
    labelKey: "avatarPicker.iconLabels.teacher",
    src: teacherPortrait,
  },
  {
    id: "support",
    labelKey: "avatarPicker.iconLabels.support",
    src: supportPortrait,
  },
  {
    id: "ops",
    labelKey: "avatarPicker.iconLabels.ops",
    src: opsPortrait,
  },
  {
    id: "finance",
    labelKey: "avatarPicker.iconLabels.finance",
    src: financePortrait,
  },
  {
    id: "boss",
    labelKey: "avatarPicker.iconLabels.boss",
    src: bossPortrait,
  },
];
