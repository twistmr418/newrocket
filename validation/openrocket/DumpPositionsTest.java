package dump;

import com.google.inject.*;
import com.google.inject.util.Modules;
import info.openrocket.core.ServicesForTesting;
import info.openrocket.core.document.OpenRocketDocument;
import info.openrocket.core.file.GeneralRocketLoader;
import info.openrocket.core.l10n.DebugTranslator;
import info.openrocket.core.l10n.Translator;
import info.openrocket.core.plugin.PluginModule;
import info.openrocket.core.rocketcomponent.*;
import info.openrocket.core.startup.Application;
import org.junit.jupiter.api.Test;
import java.io.*;
import java.util.Locale;

public class DumpPositionsTest {
    @Test
    public void dump() throws Exception {
        com.google.inject.Module debugTranslator = new AbstractModule() {
            @Override protected void configure() { bind(Translator.class).toInstance(new info.openrocket.core.l10n.ResourceBundleTranslator("l10n.messages", java.util.Locale.ENGLISH)); }
        };
        com.google.inject.Module dbOverrides = new AbstractModule() {
            @Override protected void configure() {
                bind(info.openrocket.core.database.ComponentPresetDao.class).toProvider(new info.openrocket.core.file.openrocket.OpenRocketSaverTest.EmptyComponentDbProvider());
                bind(info.openrocket.core.database.motor.MotorDatabase.class).toProvider(new info.openrocket.core.file.openrocket.OpenRocketSaverTest.MotorDbProvider());
            }
        };
        Application.setInjector(Guice.createInjector(Modules.override(new ServicesForTesting()).with(debugTranslator), new PluginModule(), dbOverrides));
        File dir = new File(System.getProperty("user.dir"), "src/main/resources/datafiles/examples");
        try (PrintWriter out = new PrintWriter(new FileWriter("/tmp/or_positions.csv"))) {
            out.println("file,id,kind,x,length,mass,cg_x");
            File[] files = dir.listFiles((d, n) -> n.endsWith(".ork"));
            java.util.Arrays.sort(files);
            for (File f : files) {
                OpenRocketDocument doc = new GeneralRocketLoader(f).load();
                Rocket rocket = doc.getRocket();
                for (RocketComponent c : rocket) {
                    if (c instanceof Rocket) continue;
                    double x = c.getComponentLocations()[0].getX();
                    double mass = c.isMassOverridden() ? c.getOverrideMass() : c.getComponentMass();
                    double cgx = c.getComponentCG().getX();
                    out.println(String.format(Locale.ROOT, "%s,%s,%s,%.9f,%.9f,%.9f,%.9f", f.getName().replace(',', ' '), c.getID(), c.getClass().getSimpleName(), x, c.getLength(), mass, cgx));
                }
            }
        }
        // CSV exports of one stored flight, in SI and in imperial units.
        OpenRocketDocument doc = new GeneralRocketLoader(new File(dir, "Dual parachute deployment.ork")).load();
        info.openrocket.core.document.Simulation sim = doc.getSimulation(0);
        info.openrocket.core.simulation.FlightDataBranch branch = sim.getSimulatedData().getBranch(0);
        info.openrocket.core.simulation.FlightDataType[] types = branch.getTypes();
        for (boolean imperial : new boolean[] {false, true}) {
            info.openrocket.core.unit.Unit[] units = new info.openrocket.core.unit.Unit[types.length];
            for (int i = 0; i < types.length; i++) {
                info.openrocket.core.unit.UnitGroup g = types[i].getUnitGroup();
                units[i] = g.getSIUnit();
                if (imperial) {
                    for (info.openrocket.core.unit.Unit u : g.getUnits()) {
                        String n = u.getUnit();
                        if (n.equals("ft") || n.equals("ft/s") || n.equals("ft/s\u00b2") || n.equals("\u00b0F") || n.equals("psi")
                                || n.equals("lb") || n.equals("lbf") || n.equals("\u00b0") || n.equals("\u00b0/s") || n.equals("in")) {
                            units[i] = u;
                        }
                    }
                }
            }
            try (FileOutputStream os = new FileOutputStream(imperial ? "/tmp/or_flight_imperial.csv" : "/tmp/or_flight_si.csv")) {
                info.openrocket.core.file.CSVExport.exportCSV(os, sim, branch, types, units, ",", 6, false, "#", true, true, true);
            }
        }
    }
}
