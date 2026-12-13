import com.google.inject.*;
import net.sf.openrocket.document.OpenRocketDocument;
import net.sf.openrocket.file.GeneralRocketLoader;
import net.sf.openrocket.startup.*;
import net.sf.openrocket.plugin.PluginModule;
import net.sf.openrocket.rocketcomponent.*;
import net.sf.openrocket.masscalc.*;
import java.io.File;
import java.util.Locale;

/** Print the structure mass, CG and inertias OpenRocket computes for each design's default configuration. */
public class DumpMass {
    public static void main(String[] a) throws Exception {
        GuiModule gui = new GuiModule();
        Application.setInjector(Guice.createInjector(gui, new PluginModule()));
        gui.startLoader();
        for (String p : a) {
            OpenRocketDocument doc = new GeneralRocketLoader(new File(p)).load();
            FlightConfiguration c = doc.getRocket().getSelectedConfiguration();
            c.setAllStages();
            RigidBody r = MassCalculator.calculateStructure(c);
            System.out.printf(Locale.ROOT, "%s,%.6f,%.6f,%.8f,%.8f%n", new File(p).getName().replace(".ork", ""), r.getMass(), r.getCM().x, r.getLongitudinalInertia(), r.getRotationalInertia());
        }
        System.exit(0);
    }
}
