"""Finite intentional faults; a passing mutant fails this gate."""
import pathlib, shutil, subprocess, tempfile

root=pathlib.Path(__file__).resolve().parents[1]
source=root/'crates/cellweave-core/src/lib.rs'
mutants=[
 ('addition','v = finite(v + self.term()?)?;', 'v = finite(v - self.term()?)?;'),
 ('cycle','return Err(CellError::Cycle);','return Err(CellError::Ref);'),
 ('sum','"SUM" => Ok(aggregate.sum),','"SUM" => Ok(0.),'),
]
out=root/'target/mutation'
out.mkdir(parents=True,exist_ok=True)
with tempfile.TemporaryDirectory(dir=out) as folder:
    dst=pathlib.Path(folder)
    for file in ('Cargo.toml','Cargo.lock','rust-toolchain.toml'):
        shutil.copy2(root/file,dst/file)
    shutil.copytree(root/'crates',dst/'crates')
    target=dst/'crates/cellweave-core/src/lib.rs'
    original=source.read_text()
    for name,old,new in mutants:
        assert original.count(old)==1,name
        target.write_text(original.replace(old,new))
        run=subprocess.run(['cargo','test','--locked','-p','cellweave-core','--test','spreadsheet'],cwd=dst,capture_output=True,text=True)
        if run.returncode==0 or 'test result: FAILED.' not in run.stdout:
            raise SystemExit(f'Mutation {name} survived or did not compile:\n{run.stdout}\n{run.stderr}')
        print(f'Killed {name}')
