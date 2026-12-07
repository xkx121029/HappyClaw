export function MobileSkeleton({ rows = 3 }: { rows?: number }) {
  return (
    <div>
      {Array.from({ length: rows }).map((_, index) => (
        <div className="m-skel-row" key={index}>
          <div
            className="m-skel"
            style={{ width: 36, height: 36, borderRadius: "var(--fn-radius-lg)" }}
          />
          <div style={{ flex: 1 }}>
            <div
              className="m-skel"
              style={{ width: "52%", height: 14, borderRadius: "var(--fn-radius-sm)" }}
            />
            <div
              className="m-skel"
              style={{
                width: "78%",
                height: 11,
                borderRadius: "var(--fn-radius-sm)",
                marginTop: 8,
              }}
            />
          </div>
        </div>
      ))}
    </div>
  );
}
