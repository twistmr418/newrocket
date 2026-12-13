import com.google.inject.Guice;
import com.google.inject.Injector;
import net.sf.openrocket.document.OpenRocketDocument;
import net.sf.openrocket.file.GeneralRocketLoader;
import net.sf.openrocket.startup.GuiModule;
import net.sf.openrocket.plugin.PluginModule;
import net.sf.openrocket.startup.Application;
import net.sf.openrocket.rocketcomponent.*;
import net.sf.openrocket.motor.*;
import net.sf.openrocket.util.Coordinate;
import java.io.*;
import java.util.*;

/** Write every motor a design uses, as OpenRocket loaded it, to <digest>.rse files. */
public class DumpMotors {
    public static void main(String[] a) throws Exception {
        GuiModule gui = new GuiModule();
        Injector inj = Guice.createInjector(gui, new PluginModule());
        Application.setInjector(inj);
        gui.startLoader();
        File out = new File(a[1]);
        out.mkdirs();
        for (int k = 0; k < a.length; k++) { if (k == 1) continue; }
        OpenRocketDocument doc = new GeneralRocketLoader(new File(a[0])).load();
        for (RocketComponent c : doc.getRocket()) {
            if (!(c instanceof MotorMount)) continue;
            MotorMount mm = (MotorMount) c;
            for (MotorConfiguration conf : mm.getMotorConfigurationSet()) {
                Motor m = conf.getMotor();
                if (!(m instanceof ThrustCurveMotor)) continue;
                ThrustCurveMotor t = (ThrustCurveMotor) m;
                File f = new File(out, t.getDigest() + ".rse");
                try (PrintWriter w = new PrintWriter(f)) {
                    double[] tp = t.getTimePoints(), fp = t.getThrustPoints();
                    Coordinate[] cg = t.getCGPoints();
                    w.printf(Locale.ROOT, "<engine-database><engine-list><engine mfg=\"%s\" code=\"%s\" dia=\"%.6f\" len=\"%.6f\" initWt=\"%.9f\" propWt=\"%.9f\" delays=\"0\" auto-calc-mass=\"0\" auto-calc-cg=\"0\"><data>%n",
                        t.getManufacturer().getSimpleName(), t.getDesignation(), t.getDiameter() * 1000, t.getLength() * 1000,
                        cg[0].weight * 1000, (cg[0].weight - cg[cg.length - 1].weight) * 1000);
                    for (int i = 0; i < tp.length; i++)
                        w.printf(Locale.ROOT, "<eng-data t=\"%.9g\" f=\"%.9g\" m=\"%.9g\" cg=\"%.9g\"/>%n", tp[i], fp[i], cg[i].weight * 1000, cg[i].x * 1000);
                    w.println("</data></engine></engine-list></engine-database>");
                }
                System.out.println("wrote " + f.getName() + " " + t.getDesignation());
            }
        }
        System.exit(0);
    }
}
