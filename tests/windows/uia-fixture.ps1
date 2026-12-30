# Windows-only local smoke. Never injects mouse/keyboard input or changes focus.
# All UI Automation writes are bound to HWNDs created in this process.
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms,UIAutomationClient,UIAutomationTypes,WindowsBase
$code = @"
using System;
using System.Threading;
using System.Windows.Automation;
using System.Windows.Forms;
public static class OpenFallUiaFixture {
    public static void Run() {
        IntPtr first = IntPtr.Zero, second = IntPtr.Zero, protectedHandle = IntPtr.Zero, lockedHandle = IntPtr.Zero;
        Form form = null;
        Exception failure = null;
        using (var ready = new ManualResetEventSlim(false)) {
            var ui = new Thread(() => {
                try {
                    using (form = new Form()) {
                        form.Text = "OpenFall disposable UIA fixture";
                        var draft = new TextBox { AccessibleName = "Draft" };
                        var other = new TextBox { AccessibleName = "Other" };
                        var protectedField = new TextBox { AccessibleName = "Protected fixture", UseSystemPasswordChar = true };
                        var readonlyField = new TextBox { AccessibleName = "Read-only fixture", ReadOnly = true };
                        form.Controls.AddRange(new Control[] { draft, other, protectedField, readonlyField });
                        var parent = form.Handle; first = draft.Handle; second = other.Handle;
                        protectedHandle = protectedField.Handle; lockedHandle = readonlyField.Handle;
                        ready.Set();
                        // Pump UIA requests without showing or activating any window.
                        Application.Run();
                    }
                } catch (Exception e) {failure=e;ready.Set();}
            });
            ui.IsBackground = true;
            ui.SetApartmentState(ApartmentState.STA);
            ui.Start();
            if (!ready.Wait(5000) || failure != null) throw new Exception("Fixture startup failed", failure);
            try {
                var a = AutomationElement.FromHandle(first);
                var b = AutomationElement.FromHandle(second);
                if (a.Current.ProcessId != System.Diagnostics.Process.GetCurrentProcess().Id ||
                    b.Current.ProcessId != a.Current.ProcessId || Automation.Compare(a,b))
                    throw new Exception("Invalid isolated control identity");
                var va=(ValuePattern)a.GetCurrentPattern(ValuePattern.Pattern);
                var vb=(ValuePattern)b.GetCurrentPattern(ValuePattern.Pattern);
                if (!AutomationElement.FromHandle(protectedHandle).Current.IsPassword ||
                    !((ValuePattern)AutomationElement.FromHandle(lockedHandle).GetCurrentPattern(ValuePattern.Pattern)).Current.IsReadOnly)
                    throw new Exception("Protected/read-only fixture not identified (protected value was never read)");
                if (va.Current.IsReadOnly || va.Current.Value != "" || vb.Current.Value != "")
                    throw new Exception("Unavailable or nonempty fixture");
                var text = "  Bonjour \u0645\u0631\u062D\u0628\u0627  ";
                va.SetValue(text);
                var reread=AutomationElement.FromHandle(first);
                if (!Automation.Compare(a,reread) || !String.Equals(((ValuePattern)reread.GetCurrentPattern(ValuePattern.Pattern)).Current.Value,text,StringComparison.Ordinal))
                    throw new Exception("Original control failed exact Unicode/whitespace readback");
                if (vb.Current.Value != "") throw new Exception("Second field was changed");
                Console.WriteLine("PASS: real Windows edit control identity, exact UTF-16/whitespace, second field unchanged, password/read-only flags; no protected value read or desktop input.");
            } finally {
                if (form!=null && form.IsHandleCreated)
                    form.BeginInvoke((Action)(() => Application.ExitThread()));
                if (!ui.Join(5000)) throw new Exception("Fixture did not stop");
            }
        }
    }
}
"@
$refs = @([System.Windows.Forms.Form].Assembly.Location,
          [System.Windows.Automation.AutomationElement].Assembly.Location,
          [System.Windows.Automation.ControlType].Assembly.Location,
          [System.Windows.Automation.AutomationIdentifier].Assembly.Location,
          [System.Windows.Rect].Assembly.Location,
          [System.Drawing.Point].Assembly.Location) | Select-Object -Unique
Add-Type -TypeDefinition $code -ReferencedAssemblies $refs -Language CSharp
[OpenFallUiaFixture]::Run()
