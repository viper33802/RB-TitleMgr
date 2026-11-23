// Dev-only VistaDB 3.5 test oracle. Never shipped.
// Runs the original VistaDB.NET20.dll (byte-patched by tools/vistadb-patch so it runs off Windows)
// to dump schemas/rows and to generate controlled databases for format diffing.
//
//   schema <file>            print database/table/column/index schema
//   dump   <file> <outdir>   write <outdir>/<Table>.jsonl, one row per line, values in table order
//   exp1   <file>            create a 1-table DB in steps, snapshotting <file>.<step> after each
using System.Text.Json;
using VistaDB;
using VistaDB.DDA;

AppDomain.CurrentDomain.AssemblyResolve += (s, e) =>
    e.Name.StartsWith("System.Management,") ? typeof(System.Management.ManagementObjectSearcher).Assembly : null;
System.Text.Encoding.RegisterProvider(System.Text.CodePagesEncodingProvider.Instance);
var dda = VistaDBEngine.Connections.OpenDDA();
string f = args[1];

switch (args[0])
{
    case "schema":
    {
        using var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.NonexclusiveReadOnly, null);
        Console.WriteLine($"PageSize={db.PageSize} Culture={db.Culture?.Name} LCID={db.Culture?.LCID} CaseSensitive={db.CaseSensitive}");
        foreach (string t in db.EnumTables())
        {
            var s = db.TableSchema(t);
            using var tb = db.OpenTable(t, false, true);
            Console.WriteLine($"TABLE {t} rows={tb.RowCount} cols={s.ColumnCount}");
            for (int i = 0; i < s.ColumnCount; i++)
            {
                var c = s[i];
                Console.WriteLine($"  col[{i}] {c.Name} {c.Type} max={c.MaxLength} cp={c.CodePage} null={c.AllowNull} enc={c.Encrypted} packed={c.Packed} fixed={c.FixedType}");
            }
            foreach (IVistaDBIndexInformation ix in s.Indexes.Values)
                Console.WriteLine($"  idx {ix.Name} key={ix.KeyExpression} pk={ix.Primary} uniq={ix.Unique}");
        }
        break;
    }
    case "dump":
    {
        string outDir = args[2];
        Directory.CreateDirectory(outDir);
        using var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.NonexclusiveReadOnly, null);
        foreach (string t in db.EnumTables())
        {
            var s = db.TableSchema(t);
            using var tb = db.OpenTable(t, false, true);
            using var w = new StreamWriter(Path.Combine(outDir, t + ".jsonl"));
            long n = 0;
            tb.First();
            while (!tb.EndOfTable)
            {
                var row = new object[s.ColumnCount];
                for (int i = 0; i < s.ColumnCount; i++)
                {
                    var v = tb.Get(i);
                    row[i] = v.IsNull ? null : v.Value is byte[] b ? Convert.ToBase64String(b) : v.Value;
                }
                w.WriteLine(JsonSerializer.Serialize(row));
                n++;
                tb.Next();
            }
            Console.WriteLine($"{t}: {n}");
        }
        break;
    }
    case "exp1":
    {
        void Snap(string tag) { File.Copy(f, $"{f}.{tag}", true); Console.WriteLine($"{tag}: {new FileInfo(f).Length} bytes"); }
        if (File.Exists(f)) File.Delete(f);
        using (var db = dda.CreateDatabase(f, false, null, 1, 1033, true)) { }
        Snap("0empty");
        using (var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.ExclusiveReadWrite, null))
        {
            var s = db.NewTable("Genres");
            s.AddColumn("Key", VistaDBType.VarChar, 250, 1252);
            s.DefineColumnAttributes("Key", false, false, false, false, null, null);
            s.AddColumn("Value", VistaDBType.NText);
            s.DefineIndex("IX_Key", "Key", true, true);
            using (var t = db.CreateTable(s, false, false)) { }
        }
        Snap("1table");
        foreach (var (k, v, tag) in new[] { ("AAAA", "{ x = \"hello\" }", "2row1"), ("BBBB", "{ y = \"world\" }", "3row2") })
        {
            using var db = dda.OpenDatabase(f, VistaDBDatabaseOpenMode.ExclusiveReadWrite, null);
            using var t = db.OpenTable("Genres", false, false);
            t.Insert(); t.PutString("Key", k); t.PutString("Value", v); t.Post();
            Snap(tag);
        }
        break;
    }
    default:
        Console.Error.WriteLine("usage: schema|dump|exp1 <file> [outdir]");
        return 2;
}
return 0;
