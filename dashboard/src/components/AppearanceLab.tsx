import { Button, Card, Input, Segmented, Slider, Switch, Tag } from "antd";
import { RotateCcw } from "lucide-react";
import { useTranslation } from "react-i18next";

import { useTheme } from "../context/ThemeContext";
import {
  RADIUS_CUSTOM_MAX,
  RADIUS_CUSTOM_MIN,
  RADIUS_SCALES,
  radiusFactorFor,
  type RadiusScale,
} from "../styles/radiusScaleStorage";
import styles from "./AppearanceLab.module.less";

/**
 * 外观实验台：圆角档位 + 实时预览。
 *
 * 只做「改完立刻能看到」这一件事——字号、配色、语言、毛玻璃已经在设置
 * 抽屉的其他分区里，这里不重复。档位写入 `html[data-radius-scale]`，
 * 同时换算成倍率交给 antd，保证 CSS 表面与 antd 控件同步变圆。
 */
export default function AppearanceLab() {
  const { t } = useTranslation();
  const { radiusScale, setRadiusScale, radiusCustom, setRadiusCustom } =
    useTheme();

  const options = RADIUS_SCALES.map((value) => ({
    value,
    label: t(
      `account.radiusScale${value.charAt(0).toUpperCase()}${value.slice(1)}`,
      value,
    ),
  }));

  return (
    <div className={styles.wrap}>
      <div className={styles.row}>
        <div className={styles.rowHead}>
          <span className={styles.label}>
            {t("account.radiusScaleLabel", "圆角")}
          </span>
          <span className={styles.value}>
            {radiusFactorFor(radiusScale, radiusCustom).toFixed(2)}×
          </span>
        </div>
        <Segmented
          block
          value={radiusScale}
          options={options}
          onChange={(value) => setRadiusScale(value as RadiusScale)}
        />
        <p className={styles.hint}>
          {t(
            "account.radiusScaleHint",
            "只调整圆角：卡片、输入框、按钮与弹层会一起变化，字号与间距保持不变。",
          )}
        </p>
      </div>

      <div className={styles.row}>
        <div className={styles.rowHead}>
          <span className={styles.label}>
            {t("account.radiusCustomLabel", "自定义圆角")}
          </span>
          <span className={styles.value}>{radiusCustom}px</span>
        </div>
        <Slider
          className={styles.slider}
          min={RADIUS_CUSTOM_MIN}
          max={RADIUS_CUSTOM_MAX}
          step={1}
          value={radiusCustom}
          onChange={(value) => setRadiusCustom(value)}
          tooltip={{
            formatter: (value) => `${value ?? radiusCustom}px`,
          }}
        />
        <p className={styles.hint}>
          {t(
            "account.radiusCustomHint",
            "拖动即切到自定义档；全站圆角沿用同一比例缩放，不会出现大小不一。",
          )}
        </p>
      </div>

      <div className={styles.preview}>
        <span className={styles.previewLabel}>
          {t("account.radiusScalePreview", "预览")}
        </span>
        <Card size="small" className={styles.previewCard}>
          <div className={styles.previewHead}>
            <strong>{t("account.radiusScalePreviewTitle", "卡片标题")}</strong>
            <Tag color="processing">
              {t("account.radiusScalePreviewTag", "示例标签")}
            </Tag>
          </div>
          <p className={styles.previewBody}>
            {t(
              "account.radiusScalePreviewBody",
              "改档位时这块会立刻跟着变，方便判断多大的圆角适合当前屏幕。",
            )}
          </p>
          <Input
            size="small"
            placeholder={t(
              "account.radiusScalePreviewInput",
              "输入框也会同步圆角",
            )}
          />
          <div className={styles.previewActions}>
            <Button size="small" type="primary">
              {t("common.confirm")}
            </Button>
            <Button size="small">{t("common.cancel")}</Button>
            <Switch size="small" defaultChecked />
          </div>
        </Card>
      </div>

      <div className={styles.footer}>
        <Button
          size="small"
          icon={<RotateCcw size={14} strokeWidth={1.8} />}
          onClick={() => setRadiusScale("standard")}
          disabled={radiusScale === "standard"}
        >
          {t("account.radiusScaleReset", "恢复标准圆角")}
        </Button>
        <span className={styles.hint}>
          {t(
            "account.radiusScaleLocalHint",
            "只保存在本机浏览器，全站立即生效。",
          )}
        </span>
      </div>
    </div>
  );
}
