/** Roaster files in the data folder that were not loaded, so a typo is not silent. */
export function MachineProblems({ problems }: { problems: string[] }) {
  if (!problems.length) return null;
  return (
    <div className="small" role="alert" style={{ color: "var(--danger)", margin: "8px 0" }}>
      {problems.map((problem) => <div key={problem}>Roaster file not loaded. {problem}</div>)}
    </div>
  );
}
