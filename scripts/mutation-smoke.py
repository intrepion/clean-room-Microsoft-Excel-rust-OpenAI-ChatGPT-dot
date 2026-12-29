"""Finite intentional faults; a passing mutant fails this gate."""
import pathlib, shutil, subprocess, tempfile

root=pathlib.Path(__file__).resolve().parents[1]
mutants=[
 ('lib.rs','addition','Ok(Value::Number(finite(a.number()? + b.number()?)?))', 'Ok(Value::Number(finite(a.number()? - b.number()?)?))'),
 ('lib.rs','cycle','return Err(CellError::Cycle);','return Err(CellError::Ref);'),
 ('lib.rs','sum','"SUM" => Ok(aggregate.sum),','"SUM" => Ok(0.),'),
 ('workbook.rs','stale_cache','self.cache.get_mut().invalidate(cell);','self.cache.get_mut().invalidate(CellRef {sheet:0,address:cell.address});'),
 ('lib.rs','conditional_branch','self.evaluate_arg(args[0])?.number()? != 0.', 'self.evaluate_arg(args[0])?.number()? == 0.'),
 ('lib.rs','criteria_inversion','if !criteria.matches(&value) {','if criteria.matches(&value) {'),
 ('lib.rs','lookup_mismatch','compare_values(&needle, &value).is_eq()', 'compare_values(&needle, &value).is_ne()'),
 ('references.rs','cut_reference_offset','self.source.translate(address, self.target),','address,'),
 ('workbook.rs','sort_direction','if *descending { order.reverse() } else { order }','if *descending { order } else { order.reverse() }'),
 ('presentation.rs','filter_inversion','return v.to_string().eq_ignore_ascii_case(query);','return !v.to_string().eq_ignore_ascii_case(query);'),
 ('lib.rs','validation_bypass','is_some_and(|rule| !rule.allows(input))','is_some_and(|rule| false && !rule.allows(input))'),
 ('advanced_formulas.rs','multi_criteria','if !criterion.matches(&v) {','if criterion.matches(&v) {'),
 ('arrays.rs','spill_collision','!self.source.input(cell).is_empty() || state.children.contains_key(&cell)','state.children.contains_key(&cell)'),
 ('selection.rs','selection_wrong_sum','sum += n;','sum -= n;'),
 ('selection.rs','selection_error_count','Value::Error(_) => summary.errors += 1,','Value::Error(_) => summary.errors += 0,'),
 ('pivot.rs','pivot_sum','self.sum += n;','self.sum -= n;'),
 ('lib.rs','boolean_function_inversion','return Ok(Value::Bool(name == "TRUE"));','return Ok(Value::Bool(name == "FALSE"));'),
 ('advanced_formulas.rs','conditional_minimum','self.total.min(number)','self.total.max(number)'),
 ('professional_formulas.rs','percentile_interpolation','numbers[high] * fraction','numbers[low] * fraction'),
 ('presentation.rs','stack_mixed_sign','&mut negative[i]','&mut positive[i]'),
 ('finance.rs','working_saturday','(1..=5).contains(&(day - 1).rem_euclid(7))','(1..=6).contains(&(day - 1).rem_euclid(7))'),
 ('printing.rs','repeat_title_capacity','page_capacity = capacity - repeat_height;','page_capacity = capacity;'),
 ('printing.rs','print_scale_ignored','let width = available_width * 100 / scale;','let width = available_width;'),
 ('printing.rs','manual_page_break','breaks.binary_search(&i).is_ok()','breaks.binary_search(&i).is_err()'),
 ('lib.rs','wrong_worksheet','let sheet = self.ctx.source.resolve(&name).ok_or(CellError::Ref)?;','let sheet = default;'),
 ('finance.rs','npv_period','period += 1.;','period += 2.;'),
 ('axis_layout.rs','collapse_inversion','groups[i].collapsed = collapsed;','groups[i].collapsed = !collapsed;'),
 ('rich_conditions.rs','scale_reversal','let ratio = self.fraction(*n);','let ratio = 1. - self.fraction(*n);'),
 ('presentation.rs','numeric_minimum','n.is_finite() && n >= min && n <= max','n.is_finite() && n <= min && n <= max'),
 ('lib.rs','delimited_literal_bypass','if text_only && !field.is_empty() {','if !text_only && !field.is_empty() {'),
 ('lib.rs','delimited_dialect_inversion','width > best.0','width < best.0'),
 ('workbook.rs','sort_table_header','Address::new(table.range.first().row() + 1, table.range.first().col())','Address::new(table.range.first().row(), table.range.first().col())'),
 ('presentation.rs','annotation_lost_on_axis','next.annotate(a, value.clone())?;','let _ = (a, value);'),
 ('presentation.rs','accounting_negative_format','5 if *number < 0. =>','5 if *number > 0. =>'),
 ('workbook.rs','protected_batch_bypass','if sheet.protected() {\n            return Err(WorkbookEditError::Protected);\n        }','if false && sheet.protected() {\n            return Err(WorkbookEditError::Protected);\n        }'),
 ('lib.rs','trace_skips_intermediate','trace.record(&start[..start.len() - self.remainder.len()], value);','trace.record("", value);'),

 ('finance.rs','dated_return_basis','(date - first) / 365.','(date - first) / 360.'),
 ('advanced_formulas.rs','xmatch_reverse','values.len() - 1 - i','i'),
 ('arrays.rs','take_wrong_end','("TAKE", true) => (n - count_abs, n)','("TAKE", true) => (0, count_abs)'),
 ('workbook.rs','goal_seek_stale_target','(n-r.target).abs()<=1e-10*r.target.abs().max(1.)','(n-r.target).abs()>=0.'),
 ('pivot.rs','slicer_inversion','!selected.iter().any(|v| v.eq_ignore_ascii_case(&value))','selected.iter().any(|v| v.eq_ignore_ascii_case(&value))'),
 ('presentation.rs','histogram_wrong_frequency','counts[i] += 1.;','counts[i] += 2.;'),

]
out=root/'target/mutation'
out.mkdir(parents=True,exist_ok=True)
with tempfile.TemporaryDirectory(dir=out) as folder:
    dst=pathlib.Path(folder)
    for file in ('Cargo.toml','Cargo.lock','rust-toolchain.toml'):
        shutil.copy2(root/file,dst/file)
    shutil.copytree(root/'crates',dst/'crates')
    mobile=[
        ('cellweave-mobile','lib.rs','mobile_wrong_sheet','s.book.set(s.active, a, text)','s.book.set(s.book.first_sheet(), a, text)'),
        ('cellweave-mobile','lib.rs','mobile_csv_replaces_whole_book','u32::from(s.book.replace_sheet(s.active, sheet).is_ok())','{ s.book = Workbook::from_sheet(sheet); s.active=s.book.first_sheet(); 1 }'),
        ('cellweave-desktop','lib.rs','clipboard_drop_blanks','edits.push((address, value));','if !value.is_empty() { edits.push((address, value)); }'),
    ]
    for crate,filename,name,old,new in [('cellweave-core',*m) for m in mutants]+mobile:
        target=dst/'crates'/crate/'src'/filename
        original=(root/'crates'/crate/'src'/filename).read_text()
        assert original.count(old)==1,name
        target.write_text(original.replace(old,new))
        run=subprocess.run(['cargo','test','--locked','-p',crate,'--tests'],cwd=dst,capture_output=True,text=True)
        if run.returncode==0 or 'test result: FAILED.' not in run.stdout:
            raise SystemExit(f'Mutation {name} survived or did not compile:\n{run.stdout}\n{run.stderr}')
        print(f'Killed {name}')
        target.write_text(original)
